/*
 * The extension `tests/c_abi.rs` uses for the function table `task` and for the wait of work on a
 * thread of its own: the unit `Demo.Tasks`, whose declarations are SOURCE (docs/spec/c-abi.md 8.5).
 */
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "puy_extension.h"

static const char SOURCE[] =
    "unit Demo.Tasks;\n"
    "interface\n"
    "type\n"
    "  TInt = reference to function(X: Integer): Integer;\n"
    "function Start(const F: TInt; X: Integer): Integer; native;\n"
    "procedure StartDetached(const F: TInt; X: Integer); native;\n"
    "function Chain(const F: TInt; X, Times: Integer): Integer; native;\n"
    "function Again(const F: TInt): Integer; native;\n"
    "function Bad(const F: TInt; Kind: Integer): Integer; native;\n"
    "function BadLater(const F: TInt): Integer; native;\n"
    "function Untouched(const F: TInt; const S: string): Boolean; native;\n"
    "function Refused(const F: TInt): Integer; native;\n"
    "function RefusedSoFar: Integer; native;\n"
    "function Offloaded(Millis: Integer): Integer; native;\n"
    "function Slow(Millis: Integer; const Target: string): Integer; native;\n"
    "function OnLane(Count: Integer): string; native;\n"
    "procedure KeepLane; native;\n"
    "function Threaded(Millis, Kind: Integer): Integer; native;\n"
    "function Report: string; native;\n"
    "implementation\n"
    "end.\n";

static const PuyCore *core;
static const PuyTask *task;

#define UNUSED (void)isolate, (void)args, (void)count, (void)result
#define FUNCTION(name)                                                                       \
  static PuyStatus name(PuyIsolate *isolate, const PuyValue *args, uint32_t count,            \
                        PuyResult *result)

/* Jobs run and dropped, data of completions freed, and calls refused. */
static atomic_int ran, dropped, freed, refused;

static PuyStatus give(PuyResult *result, PuyValue v) {
  core->result_value(result, &v);
  return PUY_OK;
}

static void sleep_ms(int ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  nanosleep(&t, 0);
}

static PuyStatus wait_for(PuyResult *result, const PuyWait *wait) {
  core->result_wait(result, wait);
  return PUY_PENDING;
}

/* ---- Tasks ---- */

/* The wait of the runtime is that of the function. */
FUNCTION(start) {
  UNUSED;
  return wait_for(result, task->spawn(isolate, args[0].u.ref, &args[1], 1, 0));
}

FUNCTION(start_detached) {
  const PuyWait *w = task->spawn(isolate, args[0].u.ref, &args[1], 1, PUY_SPAWN_DETACHED);
  UNUSED;
  w->drop(isolate, w->state);
  return PUY_OK;
}

/* Starts tasks one after another, each in `poll` with the result of the one before. */
typedef struct Chain {
  uint64_t f;
  int64_t x;
  int left;
  /* 1: polls the wait again after it ended. 2: gives `spawn` a wrong argument. 3: calls what is
   * refused in `drop` */
  int kind;
  const PuyWait *wait;
} Chain;

static PuyStatus chain_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                            PuyResult *result) {
  Chain *c = state;
  for (;;) {
    PuyStatus status;
    PuyValue x = puy_int(c->x);
    if (c->wait == 0) {
      if (c->left == 0) {
        return give(result, x);
      }
      c->left--;
      if (c->kind == 2) {
        x.kind = 77;
      }
      c->wait = task->spawn(isolate, c->f, &x, 1, 0);
    }
    status = c->wait->poll(isolate, c->wait->state, waker, result);
    if (status == PUY_PENDING) {
      return status;
    }
    if (c->kind == 1) {
      status = c->wait->poll(isolate, c->wait->state, waker, result);
    }
    c->wait->drop(isolate, c->wait->state);
    c->wait = 0;
    if (status != PUY_OK) {
      return status;
    }
    c->x = core->result_read(result)->value.u.i;
  }
}

static void count_run(void *data) {
  (void)data;
  atomic_fetch_add(&ran, 1);
}

static void count_drop(void *data) {
  (void)data;
  atomic_fetch_add(&dropped, 1);
}

static const PuyJob COUNTED = {sizeof(PuyJob), 0, 0, count_run, count_drop};

static void chain_drop(PuyIsolate *isolate, void *state) {
  Chain *c = state;
  if (c->kind == 3) {
    PuyLane *lane;
    PuyValue x = puy_int(1);
    PuyResult *result = core->result_new(isolate);
    PuyStr target = PUY_STR("not of a call");
    atomic_fetch_add(&refused, task->spawn(isolate, c->f, &x, 1, 0) == 0);
    atomic_fetch_add(&refused, task->offload(isolate, &COUNTED) == 0);
    atomic_fetch_add(&refused, task->lane_new(isolate, &lane, result) == PUY_REFUSED);
    task->set_wait_target(isolate, &target);
    core->result_free(result);
  }
  if (c->wait != 0) {
    c->wait->drop(isolate, c->wait->state);
  }
  core->release(isolate, c->f);
  free(c);
}

static PuyStatus chain_start(PuyIsolate *isolate, uint64_t f, int64_t x, int left, int kind,
                             PuyResult *result) {
  Chain *c = calloc(1, sizeof(Chain));
  PuyWait w = {sizeof(w), 0, c, chain_poll, chain_drop, 0};
  c->f = core->retain(isolate, f);
  c->x = x;
  c->left = left;
  c->kind = kind;
  return wait_for(result, &w);
}

FUNCTION(chain) {
  UNUSED;
  return chain_start(isolate, args[0].u.ref, args[1].u.i, (int)args[2].u.i, 0, result);
}

FUNCTION(again) {
  UNUSED;
  return chain_start(isolate, args[0].u.ref, 1, 1, 1, result);
}

FUNCTION(bad_later) {
  UNUSED;
  return chain_start(isolate, args[0].u.ref, 1, 1, 2, result);
}

FUNCTION(refused_in_drop) {
  UNUSED;
  return chain_start(isolate, args[0].u.ref, 5, 0, 3, result);
}

FUNCTION(refused_so_far) {
  UNUSED;
  return give(result, puy_int(atomic_load(&refused)));
}

/* Whether the text of an argument stays as it is where it is while tasks are started. */
FUNCTION(untouched) {
  char before[64];
  PuyValue x = puy_int(0);
  UNUSED;
  memcpy(before, args[1].u.text, args[1].aux);
  for (int i = 0; i < 500; i++) {
    const PuyWait *w = task->spawn(isolate, args[0].u.ref, &x, 1, PUY_SPAWN_DETACHED);
    w->drop(isolate, w->state);
  }
  return give(result, puy_int(memcmp(before, args[1].u.text, args[1].aux) == 0));
}

/* What `spawn` must not be given: the function's own result does not hide it. */
FUNCTION(bad) {
  const PuyWait *w;
  PuyValue x[2] = {puy_int(1), puy_int(2)};
  uint32_t n = 1, flags = 0;
  UNUSED;
  switch (args[1].u.i) {
    case 0: flags = 2; break;
    case 1: x[0].kind = 77; break;
    case 2: x[0] = puy_double(1.5); break;
    /* An exception of the wait, not a fatal error */
    default: n = 2; return wait_for(result, task->spawn(isolate, args[0].u.ref, x, n, flags));
  }
  w = task->spawn(isolate, args[0].u.ref, x, n, flags);
  w->drop(isolate, w->state);
  return give(result, puy_int(0));
}

/* ---- Other threads ---- */

typedef struct Work {
  int millis;
  int kind;
  char *order;
  char digit;
} Work;

static void work_run(void *data) {
  Work *w = data;
  sleep_ms(w->millis);
  if (w->order != 0) {
    size_t n = strlen(w->order);
    w->order[n] = w->digit;
    w->order[n + 1] = 0;
  }
  atomic_fetch_add(&ran, 1);
}

static void work_drop(void *data) {
  free(data);
  atomic_fetch_add(&dropped, 1);
}

static PuyJob job_of(int millis, char *order, char digit) {
  Work *w = calloc(1, sizeof(Work));
  PuyJob job = {sizeof(job), 0, w, work_run, work_drop};
  w->millis = millis;
  w->order = order;
  w->digit = digit;
  return job;
}

/* Waits for `wait`, then gives its answer. */
typedef struct Then {
  const PuyWait *wait;
  int64_t answer;
  char *text;
  PuyLane *lane;
} Then;

static PuyStatus then_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                           PuyResult *result) {
  Then *t = state;
  PuyStatus status = t->wait->poll(isolate, t->wait->state, waker, result);
  if (status != PUY_OK) {
    return status;
  }
  return give(result, t->text ? puy_utf8(t->text, strlen(t->text)) : puy_int(t->answer));
}

static void then_drop(PuyIsolate *isolate, void *state) {
  Then *t = state;
  t->wait->drop(isolate, t->wait->state);
  if (t->lane != 0) {
    /* A job put on a lane while a wait is dropped, which runs though the lane is let go of */
    const PuyWait *last = task->lane_run(t->lane, &COUNTED);
    last->drop(isolate, last->state);
    task->lane_free(t->lane);
  }
  free(t->text);
  free(t);
}

static PuyStatus then(PuyResult *result, Then t) {
  Then *state = malloc(sizeof(Then));
  PuyWait w = {sizeof(w), 0, state, then_poll, then_drop, 0};
  *state = t;
  return wait_for(result, &w);
}

FUNCTION(offloaded) {
  PuyJob job = job_of((int)args[0].u.i, 0, 0);
  Then t = {0, args[0].u.i, 0, 0};
  UNUSED;
  t.wait = task->offload(isolate, &job);
  return then(result, t);
}

FUNCTION(slow) {
  PuyStr target = {args[1].u.text, args[1].aux};
  UNUSED;
  task->set_wait_target(isolate, 0);
  task->set_wait_target(isolate, &target);
  return offloaded(isolate, args, 1, result);
}

/* Jobs that each add their digit: those of a lane run in order, whatever each takes. */
FUNCTION(on_lane) {
  Then t = {0, 0, calloc(1, 32), 0};
  int n = (int)args[0].u.i;
  UNUSED;
  if (task->lane_new(isolate, &t.lane, result) != PUY_OK) {
    free(t.text);
    return PUY_RAISE;
  }
  for (int i = 1; i <= n; i++) {
    PuyJob job = job_of(5 * (n - i), t.text, (char)('0' + i));
    if (t.wait != 0) {
      t.wait->drop(isolate, t.wait->state);
    }
    t.wait = task->lane_run(t.lane, &job);
  }
  return then(result, t);
}

/* Keeps a lane in the isolate, which `isolate_end` lets go of. */
FUNCTION(keep_lane) {
  UNUSED;
  return task->lane_new(isolate, (PuyLane **)&isolate->data, result);
}

/* ---- A thread of the extension's own ---- */

static void *thread_main(void *data) {
  PuyCompletion *c = data;
  Work *w = c->data;
  sleep_ms(w->millis);
  w->millis *= 2;
  puy_completion_done(c);
  return 0;
}

static PuyStatus threaded_finish(PuyIsolate *isolate, void *data, PuyResult *result) {
  const Work *w = data;
  (void)isolate;
  if (w->kind == 1) {
    PuyStr class_name = PUY_STR("EArgumentException");
    PuyStr message = PUY_STR("from the thread");
    return puy_raise(core, result, class_name, message);
  }
  return give(result, puy_int(w->millis));
}

static void threaded_free(void *data) {
  free(data);
  atomic_fetch_add(&freed, 1);
}

/* `Kind`: 0 gives twice `Millis`, 1 fails, 2 is done before the first poll. */
FUNCTION(threaded) {
  Work *w = calloc(1, sizeof(Work));
  PuyCompletion *c = puy_completion_new(core, w, threaded_finish, threaded_free);
  PuyWait wait = puy_completion_wait(c);
  pthread_t thread;
  UNUSED;
  w->millis = (int)args[0].u.i;
  w->kind = (int)args[1].u.i;
  if (pthread_create(&thread, 0, thread_main, c) != 0) {
    abort();
  }
  if (w->kind == 2) {
    pthread_join(thread, 0);
  } else {
    pthread_detach(thread);
  }
  return wait_for(result, &wait);
}

FUNCTION(report) {
  char text[64];
  UNUSED;
  snprintf(text, sizeof(text), "ran %d, dropped %d, freed %d", atomic_load(&ran),
           atomic_load(&dropped), atomic_load(&freed));
  return give(result, puy_utf8(text, strlen(text)));
}

static void isolate_end(PuyIsolate *isolate) { task->lane_free(isolate->data); }

/* ---- The registration table ---- */

#define COUNT(array) ((uint32_t)(sizeof(array) / sizeof((array)[0])))
#define DEF(name, call) {PUY_STR(name), call, 0, PUY_CANCEL_DROP}
#define WAITS(name, call) {PUY_STR(name), call, PUY_SUSPENDS, PUY_CANCEL_DROP}

static const PuyTableUse TABLES[] = {
    {PUY_STR(PUY_CORE_NAME), PUY_CORE_REVISION, 0},
    {PUY_STR(PUY_TASK_NAME), PUY_TASK_REVISION, 0},
};

static const PuyFunctionDef FUNCTIONS[] = {
    WAITS("Start", start),
    DEF("StartDetached", start_detached),
    WAITS("Chain", chain),
    WAITS("Again", again),
    WAITS("Bad", bad),
    WAITS("BadLater", bad_later),
    DEF("Untouched", untouched),
    WAITS("Refused", refused_in_drop),
    DEF("RefusedSoFar", refused_so_far),
    WAITS("Offloaded", offloaded),
    WAITS("Slow", slow),
    WAITS("OnLane", on_lane),
    DEF("KeepLane", keep_lane),
    WAITS("Threaded", threaded),
    DEF("Report", report),
};

static PuyUnit UNITS[] = {
    {PUY_STR("Demo.Tasks"), {SOURCE, sizeof(SOURCE) - 1}, 0, FUNCTIONS, 0, 0, COUNT(FUNCTIONS), 0,
     0, 0},
};

static const PuyExtension EXTENSION = {
    sizeof(PuyExtension),
    sizeof(PuyTableUse),
    TABLES,
    COUNT(TABLES),
    COUNT(UNITS),
    UNITS,
    sizeof(PuyUnit),
    sizeof(PuyFunctionDef),
    sizeof(PuyClassDef),
    0,
    0,
    isolate_end,
};

PUY_EXPORT const PuyExtension *puy_extension_v0(const PuyRuntime *runtime) {
  PuyStr core_name = PUY_STR(PUY_CORE_NAME), task_name = PUY_STR(PUY_TASK_NAME);
  uint64_t hash = UINT64_C(0xcbf29ce484222325);
  core = runtime->table(runtime, &core_name, PUY_CORE_REVISION);
  task = runtime->table(runtime, &task_name, PUY_TASK_REVISION);
  for (size_t i = 0; i < sizeof(SOURCE) - 1; i++) {
    hash = (hash ^ (uint8_t)SOURCE[i]) * UINT64_C(0x100000001b3);
  }
  UNITS[0].fingerprint = hash;
  return &EXTENSION;
}
