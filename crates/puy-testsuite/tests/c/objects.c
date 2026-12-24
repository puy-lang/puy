/*
 * The extension `tests/c_abi.rs` uses for references, classes, callbacks, the log and the end of an
 * isolate: the unit `Demo.Objects`, whose declarations are SOURCE (docs/spec/c-abi.md 3.3, 5, 8.3).
 */
#include <pthread.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "puy_extension.h"

static const char SOURCE[] =
    "unit Demo.Objects;\n"
    "interface\n"
    "uses System.SysUtils;\n"
    "type\n"
    "  TInt = reference to function(X: Integer): Integer;\n"
    "  TText = reference to function(const S: string): string;\n"
    "  TBox = class;\n"
    "  TGive = reference to function(X: Integer): TBox;\n"
    "  TBox = class sealed(TRefObject)\n"
    "  public\n"
    "    constructor Create(Value: Integer); native;\n"
    "    function Value: Integer; native;\n"
    "    function Same: TBox; native;\n"
    "    procedure Keep(const F: TInt); native;\n"
    "    function Run(X: Integer): Integer; native;\n"
    "    function RefCount: Integer; native;\n"
    "    function Kept: TBox; native;\n"
    "    procedure Link(Other: TBox); native;\n"
    "  end;\n"
    "  TGuarded = class sealed(TRefObject)\n"
    "  public\n"
    "    constructor Create; native;\n"
    "    function Run(const F: TInt; Other: TGuarded): Integer; native;\n"
    "  end;\n"
    "  TPair = record A, B: Integer; end;\n"
    "function Apply(const F: TInt; X: Integer): Integer; native;\n"
    "function ApplyText(const F: TText; const S: string): string; native;\n"
    "function Caught(const F: TInt; X: Integer): string; native;\n"
    "function TwiceAfterHalt(const F: TInt): Integer; native;\n"
    "function WrongCount(const F: TInt): Integer; native;\n"
    "function BadArgument(const F: TInt): Integer; native;\n"
    "function BadReference(const F: TInt): Integer; native;\n"
    "function Ask(const F: TGive): Integer; native;\n"
    "function Sum(A, B: TBox): Integer; native;\n"
    "function Bad(Kind: Integer): TBox; native;\n"
    "function BadPair: TPair; native;\n"
    "function Later(const F: TInt): Integer; native;\n"
    "function Unused: Integer; native;\n"
    "function Released: Integer; native;\n"
    "procedure Note(const S: string); native;\n"
    "procedure NoteAndFail(Kind: Integer); native;\n"
    "function NoteAndCall(const F: TInt): Integer; native;\n"
    "function NoteLater(Polls: Integer): Integer; native;\n"
    "function NoteOnThread(Millis: Integer): Integer; native;\n"
    "function NoteToTheEnd(Millis: Integer): Integer; native;\n"
    "function NoteSame(A: TBox): TBox; native;\n"
    "procedure KeepToTheEnd(const F: TInt); native;\n"
    "function Stateless: TGuarded; native;\n"
    "procedure NoteAll; native;\n"
    "procedure NoteAtEnd; native;\n"
    "procedure NullTexts; native;\n"
    "implementation\n"
    "end.\n";

static const PuyCore *core;

#define UNUSED (void)isolate, (void)args, (void)count, (void)result
#define FUNCTION(name)                                                                       \
  static PuyStatus name(PuyIsolate *isolate, const PuyValue *args, uint32_t count,           \
                        PuyResult *result)

static PuyStatus give(PuyResult *result, PuyValue v) {
  core->result_value(result, &v);
  return PUY_OK;
}

static PuyStr str(const char *s) {
  PuyStr v = {s, strlen(s)};
  return v;
}

/* Writes a record of one field. */
static void note(PuyIsolate *isolate, uint32_t level, const char *message, int64_t n) {
  PuyLogField field = {str("n"), PUY_FIELD_INT, 0, {n}, 0};
  PuyLogRecord r = {(uint32_t)sizeof(r), level, str("demo.objects"), str(message), &field, 1, 0};
  core->log(isolate, &r);
}

/* ---- Classes ---- */

/* The instances of all the isolates whose pointer was released. */
static atomic_int released;

typedef struct Box {
  int64_t value;
  uint64_t f;
  uint64_t other;
} Box;

/* What the library keeps for an isolate: a reference it lets go of at its end. */
typedef struct Data {
  uint64_t kept;
  int note;
} Data;

static PuyValue new_box(int64_t value) {
  Box *box = calloc(1, sizeof(*box));
  box->value = value;
  return puy_new_object(PUY_CLASS(0, 0), box);
}

static void box_release(PuyIsolate *isolate, void *object) {
  Box *box = object;
  PuyStatus status;
  PuyResult *mine = core->result_new(isolate);
  int64_t nanos;
  uint8_t random[4];
  PuyStr name = str("PUY_C_ABI_RELEASE");
  atomic_fetch_add(&released, 1);
  /* What section 9 allows here, and `call`, which it does not */
  if (!core->wall_clock(isolate, &nanos) ||
      core->random_fill(isolate, random, sizeof(random), mine) != PUY_OK ||
      core->env_get(isolate, &name, mine) != PUY_OK) {
    abort();
  }
  if (box->f != 0) {
    status = core->call(isolate, box->f, 0, 0, mine);
    if (status != PUY_REFUSED) {
      abort();
    }
    core->release(isolate, core->retain(isolate, box->f));
    core->release(isolate, box->f);
  }
  if (box->other != 0) {
    core->release(isolate, box->other);
  }
  core->result_free(mine);
  if (box->value >= 1000) {
    note(isolate, PUY_LOG_INFO, "released", box->value);
  }
  free(box);
}

static Box *box_of(const PuyValue *v) { return v->kind == PUY_OBJECT ? v->u.object : 0; }

FUNCTION(box_create) {
  UNUSED;
  return give(result, new_box(args[0].u.i));
}

FUNCTION(box_value) {
  UNUSED;
  return give(result, puy_int(box_of(&args[0])->value));
}

FUNCTION(box_same) {
  UNUSED;
  return give(result, args[0]);
}

FUNCTION(box_keep) {
  Box *box = box_of(&args[0]);
  uint64_t old = box->f;
  UNUSED;
  box->f = args[1].kind == PUY_REF ? core->retain(isolate, args[1].u.ref) : 0;
  if (old != 0) {
    core->release(isolate, old);
  }
  return PUY_OK;
}

FUNCTION(box_run) {
  UNUSED;
  return core->call(isolate, box_of(&args[0])->f, &args[1], 1, result);
}

FUNCTION(box_ref_count) {
  UNUSED;
  return give(result, puy_int(core->ref_count(isolate, args[0].aux)));
}

/* The reference the library keeps for the isolate: of the first instance it was asked of. */
FUNCTION(box_kept) {
  Data *data = isolate->data;
  UNUSED;
  if (data->kept == 0) {
    data->kept = core->retain(isolate, args[0].aux);
  }
  return give(result, puy_ref(data->kept));
}

FUNCTION(box_link) {
  UNUSED;
  box_of(&args[0])->other = core->retain(isolate, args[1].aux);
  return PUY_OK;
}

FUNCTION(guarded_create) {
  UNUSED;
  return give(result, puy_new_object(PUY_CLASS(0, 1), malloc(1)));
}

static void guarded_release(PuyIsolate *isolate, void *object) {
  (void)isolate;
  free(object);
}

/* 1 when the other instance is this one, plus what the callback gives. */
FUNCTION(guarded_run) {
  PuyResult *mine;
  PuyStatus status;
  PuyValue x = puy_int(0);
  UNUSED;
  if (args[2].kind == PUY_OBJECT && args[2].u.object == args[0].u.object) {
    x = puy_int(1);
  }
  mine = core->result_new(isolate);
  status = core->call(isolate, args[1].u.ref, &x, 1, mine);
  if (status == PUY_OK) {
    x.u.i += core->result_read(mine)->value.u.i;
    core->result_value(result, &x);
  } else if (status == PUY_RERAISE) {
    PuyValue v = core->result_read(mine)->value;
    core->result_value(result, &v);
  }
  core->result_free(mine);
  return status;
}

/* ---- Callbacks ---- */

FUNCTION(apply) {
  UNUSED;
  return core->call(isolate, args[0].u.ref, &args[1], 1, result);
}

/* The argument stays readable after the call, and the outcome is read and passed on. */
FUNCTION(apply_text) {
  PuyResult *mine = core->result_new(isolate);
  PuyStatus status = core->call(isolate, args[0].u.ref, &args[1], 1, mine);
  UNUSED;
  if (status == PUY_OK) {
    const PuyValue *v = &core->result_read(mine)->value;
    char text[64];
    int n = snprintf(text, sizeof(text), "%.*s>%.*s", (int)args[1].aux, args[1].u.text,
                     (int)v->aux, v->u.text);
    status = give(result, puy_utf8(text, (uint64_t)n));
  } else if (status == PUY_RERAISE) {
    core->result_value(result, &core->result_read(mine)->value);
  }
  core->result_free(mine);
  return status;
}

/* How the callback ended, as text: an exception is caught. */
FUNCTION(caught) {
  PuyResult *mine = core->result_new(isolate);
  PuyStatus status = core->call(isolate, args[0].u.ref, &args[1], 1, mine);
  const PuyOutcome *o = core->result_read(mine);
  char text[128];
  int n;
  UNUSED;
  if (status == PUY_RAISE) {
    n = snprintf(text, sizeof(text), "raise %.*s", (int)o->error->class_name.len,
                 o->error->class_name.data);
  } else {
    n = snprintf(text, sizeof(text), "%d %d %d", (int)status, (int)o->value.kind,
                 (int)(o->value.kind == PUY_REF ? core->ref_count(isolate, o->value.u.ref)
                                                : o->value.u.i));
  }
  core->result_free(mine);
  return give(result, puy_utf8(text, (uint64_t)n));
}

/* After a callback ran `Halt` no other runs, and the program ends whatever is returned. */
FUNCTION(twice_after_halt) {
  PuyValue x = puy_int(1);
  PuyResult *mine = core->result_new(isolate);
  PuyStatus first = core->call(isolate, args[0].u.ref, &x, 1, mine);
  PuyStatus second = core->call(isolate, args[0].u.ref, &x, 1, mine);
  UNUSED;
  core->result_free(mine);
  if (first != PUY_HALT || second != PUY_HALT) {
    abort();
  }
  return PUY_OK;
}

FUNCTION(wrong_count) {
  UNUSED;
  return core->call(isolate, args[0].u.ref, 0, 0, result);
}

FUNCTION(bad_argument) {
  Box *box = calloc(1, sizeof(*box));
  PuyValue v = puy_new_object(PUY_CLASS(0, 0), box);
  PuyStatus status = core->call(isolate, args[0].u.ref, &v, 1, result);
  UNUSED;
  free(box); /* The pointer stays the extension's */
  return status == PUY_FATAL ? give(result, puy_int(1)) : PUY_HALT;
}

FUNCTION(bad_reference) {
  PuyValue x = puy_ref(args[0].u.ref + 1000);
  UNUSED;
  core->call(isolate, args[0].u.ref, &x, 1, result);
  return PUY_OK;
}

/* An instance of the library from a callback has its pointer. */
FUNCTION(ask) {
  PuyValue x = puy_int(7);
  PuyResult *mine = core->result_new(isolate);
  PuyStatus status = core->call(isolate, args[0].u.ref, &x, 1, mine);
  const PuyValue *v = &core->result_read(mine)->value;
  int64_t n = status == PUY_OK && box_of(v) != 0 ? box_of(v)->value : -(int64_t)v->kind;
  UNUSED;
  core->result_free(mine);
  return give(result, puy_int(n));
}

FUNCTION(sum) {
  int64_t n = 0;
  UNUSED;
  for (uint32_t i = 0; i < count; i++) {
    n += args[i].kind == PUY_NIL ? 100 : box_of(&args[i])->value;
  }
  return give(result, puy_int(n));
}

FUNCTION(bad) {
  PuyValue v;
  PuyError e;
  UNUSED;
  switch (args[0].u.i) {
    case 0: return give(result, puy_new_object(PUY_CLASS(0, 1), malloc(1)));
    case 1: return give(result, puy_new_object(PUY_CLASS(0, 7), 0));
    case 2: v = new_box(1); v.flags = 1; return give(result, v);
    case 3: give(result, new_box(1)); return PUY_RERAISE;
    case 4: /* Not used: the runtime releases it */
      give(result, new_box(1));
      memset(&e, 0, sizeof(e));
      e.size = (uint32_t)sizeof(e);
      e.class_name = str("EArgumentException");
      e.message = str("no box");
      core->result_error(result, &e);
      return PUY_RAISE;
    case 5: give(result, new_box(1)); return give(result, puy_nil());
    case 6: return give(result, puy_ref(((Data *)isolate->data)->kept));
    default: core->release(isolate, 77); return PUY_OK;
  }
}

FUNCTION(bad_pair) {
  Box *box = calloc(1, sizeof(*box));
  PuyValue fields[2] = {puy_new_object(PUY_CLASS(0, 0), box), puy_int(1)};
  UNUSED;
  give(result, puy_items(PUY_RECORD, fields, 2));
  free(box);
  return PUY_OK;
}

/* A wait keeps the callable value, and may not call it while it is polled. */
static PuyStatus later_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                            PuyResult *result) {
  uint64_t f = *(uint64_t *)state;
  PuyValue x = puy_int(1);
  (void)waker;
  return give(result, puy_int(core->call(isolate, f, &x, 1, result)));
}

static void later_drop(PuyIsolate *isolate, void *state) {
  core->release(isolate, *(uint64_t *)state);
  free(state);
}

FUNCTION(later) {
  uint64_t *f = malloc(sizeof(*f));
  PuyWait w = {(uint32_t)sizeof(w), 0, f, later_poll, later_drop, 0};
  UNUSED;
  *f = core->retain(isolate, args[0].u.ref);
  core->result_wait(result, &w);
  return PUY_PENDING;
}

/* An instance in a result the library frees is released after the function. */
FUNCTION(unused_object) {
  PuyResult *mine = core->result_new(isolate);
  UNUSED;
  give(mine, new_box(1));
  core->result_free(mine);
  return give(result, puy_int(atomic_load(&released)));
}

FUNCTION(released_so_far) {
  UNUSED;
  return give(result, puy_int(atomic_load(&released)));
}

/* ---- The log ---- */

FUNCTION(note_text) {
  char text[64];
  UNUSED;
  snprintf(text, sizeof(text), "%.*s", (int)args[0].aux, args[0].u.text);
  note(isolate, PUY_LOG_DEBUG, "too low", 0);
  note(isolate, PUY_LOG_INFO, text, 1);
  note(isolate, PUY_LOG_WARN, text, 2);
  return PUY_OK;
}

FUNCTION(note_and_fail) {
  PuyError e;
  UNUSED;
  memset(&e, 0, sizeof(e));
  e.size = (uint32_t)sizeof(e);
  e.class_name = str("EArgumentException");
  e.message = str("failed");
  note(isolate, PUY_LOG_INFO, "before the end", args[0].u.i);
  if (args[0].u.i == 1) {
    return PUY_HALT;
  }
  core->result_error(result, &e);
  return args[0].u.i == 0 ? PUY_RAISE : PUY_FATAL;
}

FUNCTION(note_and_call) {
  PuyValue x = puy_int(1);
  PuyStatus status;
  UNUSED;
  note(isolate, PUY_LOG_INFO, "before the call", 1);
  status = core->call(isolate, args[0].u.ref, &x, 1, result);
  note(isolate, PUY_LOG_INFO, "after the call", 2);
  return status;
}

static PuyStatus note_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                           PuyResult *result) {
  int64_t *left = state;
  note(isolate, PUY_LOG_INFO, "poll", *left);
  if ((*left)-- > 0) {
    waker->functions->wake(waker->data);
    return PUY_PENDING;
  }
  return give(result, puy_int(42));
}

static void note_drop(PuyIsolate *isolate, void *state) {
  note(isolate, PUY_LOG_INFO, "drop", 0);
  free(state);
}

FUNCTION(note_later) {
  int64_t *left = malloc(sizeof(*left));
  PuyWait w = {(uint32_t)sizeof(w), 0, left, note_poll, note_drop, 0};
  UNUSED;
  *left = args[0].u.i;
  note(isolate, PUY_LOG_INFO, "start", *left);
  core->result_wait(result, &w);
  return PUY_PENDING;
}

/* A wait that a thread wakes twice: to be polled again, and when it is done. Each poll writes a
 * record. */
typedef struct Slow {
  pthread_mutex_t lock;
  pthread_t thread;
  PuyWaker waker;
  int millis, done;
} Slow;

static void slow_wake(Slow *s, int done) {
  struct timespec t = {s->millis / 1000, s->millis % 1000 * 1000000L};
  nanosleep(&t, 0);
  pthread_mutex_lock(&s->lock);
  s->done = done;
  s->waker.functions->wake(s->waker.data);
  pthread_mutex_unlock(&s->lock);
}

static void *slow_main(void *data) {
  slow_wake(data, 0);
  slow_wake(data, 1);
  return 0;
}

static PuyStatus slow_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                           PuyResult *result) {
  Slow *s = state;
  int first = s->waker.functions == 0, done;
  pthread_mutex_lock(&s->lock);
  if (!first) {
    s->waker.functions->drop(s->waker.data);
  }
  s->waker.functions = waker->functions;
  s->waker.data = waker->functions->clone(waker->data);
  done = s->done;
  pthread_mutex_unlock(&s->lock);
  if (first && pthread_create(&s->thread, 0, slow_main, s) != 0) {
    abort();
  }
  note(isolate, PUY_LOG_INFO, "slow", done);
  return done ? give(result, puy_int(7)) : PUY_PENDING;
}

static void slow_drop(PuyIsolate *isolate, void *state) {
  Slow *s = state;
  (void)isolate;
  pthread_join(s->thread, 0);
  s->waker.functions->drop(s->waker.data);
  free(s);
}

FUNCTION(note_on_thread) {
  Slow *s = calloc(1, sizeof(*s));
  PuyWait w = {(uint32_t)sizeof(w), 0, s, slow_poll, slow_drop, 0};
  UNUSED;
  pthread_mutex_init(&s->lock, 0);
  s->millis = (int)args[0].u.i;
  core->result_wait(result, &w);
  return PUY_PENDING;
}

/* A record, and a reference as the result. */
FUNCTION(note_same) {
  UNUSED;
  note(isolate, PUY_LOG_INFO, "same", 0);
  return give(result, args[0]);
}

/* The reference `isolate_end` lets go of. */
FUNCTION(keep_to_the_end) {
  UNUSED;
  ((Data *)isolate->data)->kept = core->retain(isolate, args[0].u.ref);
  return PUY_OK;
}

/* An instance without a value: every one has the same pointer. */
FUNCTION(stateless) {
  UNUSED;
  return give(result, puy_new_object(PUY_CLASS(0, 1), 0));
}

/* A record with a field of each kind, unknown ones, and text that is not UTF-8. */
FUNCTION(note_all) {
  static const PuyStr logger = PUY_STR("demo.objects");
  PuyLogField inner[2] = {
      {str("method"), PUY_FIELD_TEXT, 0, {0}, 3},
      {str("deep"), PUY_FIELD_GROUP, 0, {0}, 1},
  };
  PuyLogField fields[8] = {
      {str("null"), PUY_FIELD_NULL, 0, {0}, 0},   {str("yes"), PUY_FIELD_BOOL, 0, {1}, 0},
      {str("int"), PUY_FIELD_INT, 0, {-5}, 0},    {str("uint"), PUY_FIELD_UINT, 0, {-1}, 0},
      {str("real"), PUY_FIELD_DOUBLE, 0, {0}, 0}, {str("text"), PUY_FIELD_TEXT, 0, {0}, 5},
      {str("group"), PUY_FIELD_GROUP, 0, {0}, 2}, {str("odd"), 99, 0, {0}, 0},
  };
  PuyLogRecord r = {(uint32_t)sizeof(r), 9, logger, str("all\xff"), fields, 8, 0};
  UNUSED;
  inner[0].u.text = "GET";
  inner[1].u.fields = inner; /* A group that holds itself ends somewhere */
  inner[1].len = 0;
  fields[4].u.f = 1.5;
  fields[5].u.text = "a b\"c";
  fields[6].u.fields = inner;
  if (!core->log_enabled(isolate, PUY_LOG_INFO, &logger) ||
      core->log_enabled(isolate, PUY_LOG_DEBUG, &logger)) {
    return PUY_FATAL;
  }
  core->log(isolate, &r);
  return PUY_OK;
}

/* A text that is NULL: the logger has no name, and a variable without one fails. */
FUNCTION(null_texts) {
  UNUSED;
  core->log(isolate, 0);
  if (!core->log_enabled(isolate, PUY_LOG_INFO, 0) || core->log_enabled(isolate, PUY_LOG_DEBUG, 0)) {
    return PUY_FATAL;
  }
  return core->env_get(isolate, 0, result);
}

FUNCTION(note_at_end) {
  UNUSED;
  ((Data *)isolate->data)->note = 1;
  return PUY_OK;
}

/* ---- The registration table ---- */

static void *isolate_start(PuyIsolate *isolate) {
  (void)isolate;
  return calloc(1, sizeof(Data));
}

static void isolate_end(PuyIsolate *isolate) {
  Data *data = isolate->data;
  int64_t nanos;
  if (!core->wall_clock(isolate, &nanos)) {
    abort();
  }
  if (data->kept != 0) {
    core->release(isolate, data->kept);
  }
  if (data->note) {
    note(isolate, PUY_LOG_INFO, "end", atomic_load(&released));
  }
  free(data);
}

#define DEF(name, f) {PUY_STR(name), f, 0, PUY_CANCEL_DROP}
#define CALLS(name, f) {PUY_STR(name), f, PUY_CALLS_BACK, PUY_CANCEL_DROP}
#define WAITS(name, f) {PUY_STR(name), f, PUY_SUSPENDS, PUY_CANCEL_DROP}
#define COUNT(array) ((uint32_t)(sizeof(array) / sizeof((array)[0])))

static const PuyFunctionDef FUNCTIONS[] = {
    DEF("TBox.Create", box_create),
    DEF("TBox.Value", box_value),
    DEF("TBox.Same", box_same),
    DEF("TBox.Keep", box_keep),
    CALLS("TBox.Run", box_run),
    DEF("TBox.RefCount", box_ref_count),
    DEF("TBox.Kept", box_kept),
    DEF("TBox.Link", box_link),
    DEF("TGuarded.Create", guarded_create),
    CALLS("TGuarded.Run", guarded_run),
    CALLS("Apply", apply),
    CALLS("ApplyText", apply_text),
    CALLS("Caught", caught),
    CALLS("TwiceAfterHalt", twice_after_halt),
    CALLS("WrongCount", wrong_count),
    CALLS("BadArgument", bad_argument),
    CALLS("BadReference", bad_reference),
    CALLS("Ask", ask),
    DEF("Sum", sum),
    DEF("Bad", bad),
    DEF("BadPair", bad_pair),
    WAITS("Later", later),
    DEF("Unused", unused_object),
    DEF("Released", released_so_far),
    DEF("Note", note_text),
    DEF("NoteAndFail", note_and_fail),
    CALLS("NoteAndCall", note_and_call),
    WAITS("NoteLater", note_later),
    WAITS("NoteOnThread", note_on_thread),
    {PUY_STR("NoteToTheEnd"), note_on_thread, PUY_SUSPENDS, PUY_CANCEL_COMPLETE},
    DEF("NoteSame", note_same),
    DEF("KeepToTheEnd", keep_to_the_end),
    DEF("Stateless", stateless),
    DEF("NoteAll", note_all),
    DEF("NoteAtEnd", note_at_end),
    DEF("NullTexts", null_texts),
};

static const PuyClassDef CLASSES[] = {
    {PUY_STR("TBox"), box_release, 0, 0},
    {PUY_STR("TGuarded"), guarded_release, PUY_NO_REENTRY, 0},
};

static const PuyTableUse TABLES[] = {{PUY_STR(PUY_CORE_NAME), PUY_CORE_REVISION, 0}};

static PuyUnit unit = {
    PUY_STR("Demo.Objects"), PUY_STR(SOURCE),  0, FUNCTIONS, CLASSES, 0,
    COUNT(FUNCTIONS),        COUNT(CLASSES), 0, 0,
};

static const PuyExtension EXTENSION = {
    (uint32_t)sizeof(PuyExtension),
    (uint32_t)sizeof(PuyTableUse),
    TABLES,
    COUNT(TABLES),
    1,
    &unit,
    (uint32_t)sizeof(PuyUnit),
    (uint32_t)sizeof(PuyFunctionDef),
    (uint32_t)sizeof(PuyClassDef),
    0,
    isolate_start,
    isolate_end,
};

const PuyExtension *puy_extension_v0(const PuyRuntime *runtime) {
  PuyStr name = PUY_STR(PUY_CORE_NAME);
  core = runtime->table(runtime, &name, PUY_CORE_REVISION);
  unit.fingerprint = UINT64_C(0xcbf29ce484222325);
  for (const char *p = SOURCE; *p != 0; p++) {
    unit.fingerprint = (unit.fingerprint ^ (uint8_t)*p) * UINT64_C(0x100000001b3);
  }
  return &EXTENSION;
}
