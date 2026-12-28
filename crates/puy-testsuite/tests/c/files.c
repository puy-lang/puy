/*
 * The extension `tests/c_abi.rs` uses for the function table `file`: the unit `Demo.Files`, whose
 * declarations are SOURCE (docs/spec/c-abi.md 8.6). With UNSAID, they do not say that it uses files.
 */
#include <stdlib.h>
#include <string.h>

#include "puy_extension.h"

static const char SOURCE[] =
    "unit Demo.Files;\n"
    "interface\n"
#ifndef UNSAID
    "uses\n"
    "  System.FileSystem.Internal;\n"
#endif
    "type\n"
    "  TProc = reference to procedure;\n"
    "function Load(const Path: UTF8String): TArray<Byte>; native;\n"
    "function Steps(const Path: UTF8String): string; native;\n"
    "function Sum(const Path: UTF8String; Entries: Boolean): Int64; native;\n"
    "function KindOf(const Path: UTF8String): Int64; native;\n"
    "procedure Wrong(Kind: Integer); native;\n"
    "function SizeOfObject(const O: TRefObject): Int64; native;\n"
    "function SeekWrongly(const O: TRefObject): Int64; native;\n"
    "function SizeOfCallable(const F: TProc): Int64; native;\n"
    "function Refused(const Path: UTF8String): Boolean; native;\n"
    "function RefusedSoFar: Integer; native;\n"
    "implementation\n"
    "end.\n";

static const PuyCore *core;
static const PuyFiles *files;
static int refused;

#define UNUSED (void)isolate, (void)args, (void)count, (void)result
#define FUNCTION(name)                                                                       \
  static PuyStatus name(PuyIsolate *isolate, const PuyValue *args, uint32_t count,            \
                        PuyResult *result)

static PuyStatus give(PuyResult *result, PuyValue v) {
  core->result_value(result, &v);
  return PUY_OK;
}

static PuyStatus wait_for(PuyResult *result, const PuyWait *wait) {
  core->result_wait(result, wait);
  return PUY_PENDING;
}

static PuyStr path_of(const PuyValue *v) {
  PuyStr s;
  s.data = v->u.text;
  s.len = v->aux;
  return s;
}

/* The wait of the runtime is that of the function. */
FUNCTION(load) {
  PuyStr path = path_of(&args[0]);
  UNUSED;
  return wait_for(result, files->read_all(isolate, &path));
}

/* A wait for one operation after another: `next` starts the one of `step` with the outcome of the
 * one before in `result`, or returns NULL when `result` holds the value of the function. */
typedef struct Work Work;
struct Work {
  const PuyWait *(*next)(PuyIsolate *isolate, Work *work, PuyStatus status, PuyResult *result);
  const PuyWait *wait;
  uint64_t file;
  int step;
  /* 1: `next` is asked after a failure too. */
  int any;
  char text[8];
  uint64_t path_len;
  char path[64];
};

static PuyStatus work_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                           PuyResult *result) {
  Work *w = state;
  for (;;) {
    PuyStatus status = w->wait->poll(isolate, w->wait->state, waker, result);
    if (status == PUY_PENDING) {
      return status;
    }
    w->wait->drop(isolate, w->wait->state);
    w->wait = 0;
    if (status != PUY_OK && !w->any) {
      return status;
    }
    w->wait = w->next(isolate, w, status, result);
    if (w->wait == 0) {
      return PUY_OK;
    }
  }
}

static void work_drop(PuyIsolate *isolate, void *state) {
  Work *w = state;
  if (w->wait != 0) {
    w->wait->drop(isolate, w->wait->state);
  }
  if (w->file != 0) {
    core->release(isolate, w->file);
  }
  if (w->step < 0) {
    PuyStr path = {w->path, w->path_len};
    refused = files->read_all(isolate, &path) == 0;
  }
  free(w);
}

static PuyStatus work(PuyResult *result, Work start, PuyStr path, const PuyWait *first) {
  Work *w = malloc(sizeof(Work));
  PuyWait wait = {sizeof(PuyWait), 0, w, work_poll, work_drop, 0};
  *w = start;
  w->wait = first;
  w->path_len = path.len < sizeof(w->path) ? path.len : sizeof(w->path);
  memcpy(w->path, path.data, w->path_len);
  return wait_for(result, &wait);
}

/* Writes a file, reads a part of it back, and closes it. */
static const PuyWait *steps_next(PuyIsolate *isolate, Work *w, PuyStatus status,
                                 PuyResult *result) {
  PuyValue got = core->result_read(result)->value;
  (void)status;
  switch (w->step++) {
  case 0:
    w->file = core->retain(isolate, got.u.ref);
    return files->write(isolate, w->file, "abcdef", 6);
  case 1:
    return files->seek(isolate, w->file, -4, PUY_SEEK_END);
  case 2:
    w->text[0] = (char)('0' + got.u.i);
    return files->read(isolate, w->file, 3);
  case 3:
    memcpy(&w->text[1], got.u.bytes, got.aux);
    return files->file_size(isolate, w->file);
  case 4:
    w->text[4] = (char)('0' + got.u.i);
    return files->close(isolate, w->file);
  case 5:
    /* Closing it again does nothing */
    return files->close(isolate, w->file);
  default:
    give(result, puy_utf8(w->text, 5));
    return 0;
  }
}

FUNCTION(steps) {
  PuyStr path = path_of(&args[0]);
  Work w = {steps_next, 0, 0, 0, 0, "", 0, ""};
  UNUSED;
  return work(result, w, path, files->open(isolate, &path, PUY_FILE_CREATE));
}

/* The numbers of the attributes of a path, a time as whether it is kept; or the kinds and the
 * lengths of the names of the entries of a directory. */
static const PuyWait *sum_next(PuyIsolate *isolate, Work *w, PuyStatus status, PuyResult *result) {
  PuyValue got = core->result_read(result)->value;
  int64_t sum = 0;
  (void)isolate, (void)w, (void)status;
  for (uint64_t i = 0; i < got.aux; i++) {
    const PuyValue *item = &got.u.items[i];
    if (got.kind == PUY_ARRAY) {
      sum += item->u.items[1].u.i * 1000 + (int64_t)item->u.items[0].aux;
    } else if (i < 3) {
      sum = sum * 100 + item->u.i;
    } else {
      sum = sum * 10 + (item->kind == PUY_INT);
    }
  }
  give(result, puy_int(sum));
  return 0;
}

FUNCTION(sum) {
  PuyStr path = path_of(&args[0]);
  Work w = {sum_next, 0, 0, 0, 0, "", 0, ""};
  UNUSED;
  return work(result, w, path,
              args[1].u.i ? files->list(isolate, &path) : files->info(isolate, &path, 1));
}

/* The `TIOErrorKind` of the failure to read a file, and 0 without one. */
static const PuyWait *kind_next(PuyIsolate *isolate, Work *w, PuyStatus status, PuyResult *result) {
  const PuyError *e = core->result_read(result)->error;
  (void)isolate, (void)w;
  give(result, puy_int(status == PUY_RAISE && e->extra == PUY_EXTRA_HOST ? e->io_kind : 0));
  return 0;
}

FUNCTION(kind_of) {
  PuyStr path = path_of(&args[0]);
  Work w = {kind_next, 0, 0, 0, 1, "", 0, ""};
  UNUSED;
  return work(result, w, path, files->read_all(isolate, &path));
}

/* The wait is let go of: what is wrong is fatal all the same. */
FUNCTION(wrong) {
  PuyStr path = PUY_STR("any"), bad = PUY_STR("\xff");
  const PuyWait *w = 0;
  UNUSED;
  switch (args[0].u.i) {
  case 0:
    w = files->open(isolate, &path, 4);
    break;
  case 1:
    w = files->read_all(isolate, &bad);
    break;
  case 2:
    w = files->rename(isolate, &path, 0);
    break;
  case 3:
    w = files->set_time(isolate, &path, 3, 0);
    break;
  case 4:
    w = files->info(isolate, &path, 2);
    break;
  case 5:
    w = files->create_dir(isolate, &path, 2);
    break;
  default:
    w = files->set_read_only(isolate, &path, 2);
    break;
  }
  w->drop(isolate, w->state);
  return PUY_OK;
}

/* The size of what may not be a file. */
FUNCTION(size_of) {
  UNUSED;
  return wait_for(result, files->file_size(isolate, args[0].u.ref));
}

/* Moves in a file from where there is no such place. */
FUNCTION(seek_wrongly) {
  UNUSED;
  return wait_for(result, files->seek(isolate, args[0].u.ref, 0, 3));
}

/* Asks for an operation in the `drop` of its wait. */
static const PuyWait *refused_next(PuyIsolate *isolate, Work *w, PuyStatus status,
                                   PuyResult *result) {
  (void)isolate, (void)w, (void)status;
  give(result, puy_int(1));
  return 0;
}

FUNCTION(refused_in_drop) {
  PuyStr path = path_of(&args[0]);
  Work w = {refused_next, 0, 0, -1, 1, "", 0, ""};
  UNUSED;
  return work(result, w, path, files->read_all(isolate, &path));
}

FUNCTION(refused_so_far) {
  UNUSED;
  return give(result, puy_int(refused));
}

/* ---- The registration table ---- */

#define COUNT(array) ((uint32_t)(sizeof(array) / sizeof((array)[0])))
#define WAITS(name, call) {PUY_STR(name), call, PUY_SUSPENDS, PUY_CANCEL_DROP}

static const PuyTableUse TABLES[] = {
    {PUY_STR(PUY_CORE_NAME), PUY_CORE_REVISION, 0},
    {PUY_STR(PUY_FILE_NAME), PUY_FILE_REVISION, 0},
};

static const PuyFunctionDef FUNCTIONS[] = {
    WAITS("Load", load),
    WAITS("Steps", steps),
    WAITS("Sum", sum),
    WAITS("KindOf", kind_of),
    {PUY_STR("Wrong"), wrong, 0, PUY_CANCEL_DROP},
    WAITS("SizeOfObject", size_of),
    WAITS("SeekWrongly", seek_wrongly),
    WAITS("SizeOfCallable", size_of),
    WAITS("Refused", refused_in_drop),
    {PUY_STR("RefusedSoFar"), refused_so_far, 0, PUY_CANCEL_DROP},
};

static PuyUnit UNITS[] = {
    {PUY_STR("Demo.Files"), {SOURCE, sizeof(SOURCE) - 1}, 0, FUNCTIONS, 0, 0, COUNT(FUNCTIONS), 0,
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
    0,
};

PUY_EXPORT const PuyExtension *puy_extension_v0(const PuyRuntime *runtime) {
  PuyStr core_name = PUY_STR(PUY_CORE_NAME), file_name = PUY_STR(PUY_FILE_NAME);
  uint64_t hash = UINT64_C(0xcbf29ce484222325);
  core = runtime->table(runtime, &core_name, PUY_CORE_REVISION);
  files = runtime->table(runtime, &file_name, PUY_FILE_REVISION);
  for (size_t i = 0; i < sizeof(SOURCE) - 1; i++) {
    hash = (hash ^ (uint8_t)SOURCE[i]) * UINT64_C(0x100000001b3);
  }
  UNITS[0].fingerprint = hash;
  return &EXTENSION;
}
