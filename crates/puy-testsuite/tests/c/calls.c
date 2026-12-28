/*
 * The extension `tests/c_abi.rs` calls: the unit `Demo.C`, whose declarations are SOURCE. Each
 * function shows one thing a call passes or one way it ends (docs/spec/c-abi.md 4 to 8).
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
    "unit Demo.C;\n"
    "interface\n"
    "uses System.SysUtils;\n"
    "type\n"
    "  EDemoError = class(Exception);\n"
    "  TSmall = -5..5;\n"
    "  TCount = 0..4000000000;\n"
    "  TOwn = type Integer;\n"
    "  TDigit = type Byte;\n"
    "  TPoint = record X: Double; Name: string; end;\n"
    "  TSeries = record\n"
    "    I: TArray<Integer>; C: TArray<Cardinal>; L: TArray<Int64>; U: TArray<UInt64>;\n"
    "    W: TArray<Word>; F: TArray<Boolean>; S: TArray<Single>; D: TArray<Double>;\n"
    "    B: TArray<Byte>; T: TArray<string>;\n"
    "  end;\n"
    "  TOuter = record Name: string; Series: TSeries; Rows: TArray<TArray<Single>>; end;\n"
    "function Add(A, B: Integer): Integer; native;\n"
    "function Nine(A, B, C, D, E, F, G, H, I: Integer): Integer; native;\n"
    "function Half(const S: Single; const D: Double): Double; native;\n"
    "function Kinds(const S: string; const U: UTF8String; const B: TArray<Byte>): string; native;\n"
    "function Echo(const S: string): string; native;\n"
    "function EchoUtf8(const S: UTF8String): UTF8String; native;\n"
    "function Repeated(B: Byte; Count: Int64): TArray<Byte>; native;\n"
    "function Greeting(Wide: Boolean): string; native;\n"
    "function Mirror(const Points: TArray<TPoint>): TArray<TPoint>; native;\n"
    "function NumberKinds(const I: TArray<Integer>; const C: TArray<Cardinal>;\n"
    "  const L: TArray<Int64>; const U: TArray<UInt64>; const W: TArray<Word>;\n"
    "  const F: TArray<Boolean>; const S: TArray<Single>; const D: TArray<Double>): string; native;\n"
    "function RangeKinds(const I: TArray<TSmall>; const C: TArray<TCount>;\n"
    "  const O: TArray<TOwn>; const B: TArray<TDigit>): string; native;\n"
    "function CopiedKinds(const I: TArray<Integer>; const C: TArray<Cardinal>;\n"
    "  const U: TArray<UInt64>; const S: TArray<Single>; const D: TArray<Double>): string; native;\n"
    "function CopiedCardinals(const A: TArray<Cardinal>): TArray<Cardinal>; native;\n"
    "function CopiedUInt64s(const A: TArray<UInt64>): TArray<UInt64>; native;\n"
    "function CopiedSingles(const A: TArray<Single>): TArray<Single>; native;\n"
    "function CopiedDoubles(const A: TArray<Double>): TArray<Double>; native;\n"
    "function EchoIntegers(const A: TArray<Integer>): TArray<Integer>; native;\n"
    "function EchoCardinals(const A: TArray<Cardinal>): TArray<Cardinal>; native;\n"
    "function EchoUInt64s(const A: TArray<UInt64>): TArray<UInt64>; native;\n"
    "function EchoSingles(const A: TArray<Single>): TArray<Single>; native;\n"
    "function EchoDoubles(const A: TArray<Double>): TArray<Double>; native;\n"
    "function Widened(const A: TArray<Integer>): TArray<Double>; native;\n"
    "function OneByOne: TArray<Integer>; native;\n"
    "function InPlace(const A, B: TArray<Integer>): Boolean; native;\n"
    "function InPlaceCallsBack(const A, B: TArray<Integer>): Boolean; native;\n"
    "function Rows(const M: TArray<TArray<Integer>>): TArray<TArray<Integer>>; native;\n"
    "function RowKinds(const I: TArray<TArray<Integer>>; const C: TArray<TArray<Cardinal>>;\n"
    "  const W: TArray<TArray<Word>>; const S: TArray<TArray<Single>>;\n"
    "  const D: TArray<TArray<TArray<Double>>>; const B: TArray<TArray<Byte>>;\n"
    "  const T: TArray<TArray<string>>): string; native;\n"
    "function SeriesKinds(const S: TSeries): string; native;\n"
    "function OuterKinds(const A: TArray<TOuter>): string; native;\n"
    "function OuterKindsCallsBack(const A: TArray<TOuter>): string; native;\n"
    "function EchoOuter(const A: TArray<TOuter>): TArray<TOuter>; native;\n"
    "function BadNumbers(Kind: Integer): TArray<Word>; native;\n"
    "function RereadNumbers: TArray<Integer>; native;\n"
    "function Reread: string; native;\n"
    "function Truncated(const S: string; Capacity: Integer): string; native;\n"
    "procedure Touch; native;\n"
    "procedure Fail(Kind: Integer); native;\n"
    "function Bad(Kind: Integer): Integer; native;\n"
    "procedure BadProcedure; native;\n"
    "function BadWait(Kind: Integer): Integer; native;\n"
    "procedure Stop; native;\n"
    "function Env(const Name: string): string; native;\n"
    "procedure PutEnv(const Name, Value: string); native;\n"
    "function EnvHas(const Name: string): Boolean; native;\n"
    "function Clock: Int64; native;\n"
    "function RandomDiffers: Boolean; native;\n"
    "function Memory: Integer; native;\n"
    "function RefusedCall: Integer; native;\n"
    "function CountDown(Steps: Integer): string; native;\n"
    "function OnThread(Millis: Integer): Integer; native;\n"
    "function LaterFail: Integer; native;\n"
    "function PollEnv(const Name: string): string; native;\n"
    "function WaitDrop(Polls: Integer): Integer; native;\n"
    "function WaitDetach(Polls: Integer): Integer; native;\n"
    "function WaitComplete(Polls: Integer): Integer; native;\n"
    "function Report: string; native;\n"
    "function Calls: Integer; native;\n"
    "procedure Keep; native;\n"
    "procedure Ignored; native;\n"
    "function Ends: Integer; native;\n"
    "implementation\n"
    "end.\n";

static const PuyCore *core;

#define UNUSED (void)isolate, (void)args, (void)count, (void)result
#define FUNCTION(name)                                                                       \
  static PuyStatus name(PuyIsolate *isolate, const PuyValue *args, uint32_t count,            \
                        PuyResult *result)

/* What the program sees of the waits: how many were dropped and abandoned. */
static atomic_int drops, abandons, ends;

static PuyStatus give(PuyResult *result, PuyValue v) {
  core->result_value(result, &v);
  return PUY_OK;
}

static PuyStatus give_text(PuyResult *result, const char *text) {
  return give(result, puy_utf8(text, strlen(text)));
}

static PuyStr str(const char *text) {
  PuyStr s;
  s.data = text;
  s.len = strlen(text);
  return s;
}

/* The UTF-8 of a string argument, to be freed. */
static char *utf8_of(const PuyValue *v, uint64_t *len) {
  char *text;
  if (v->kind == PUY_UTF16) {
    *len = core->utf16_to_utf8(v->u.units, v->aux, 0, 0);
    text = malloc(*len + 1);
    core->utf16_to_utf8(v->u.units, v->aux, text, *len);
  } else {
    *len = v->aux;
    text = malloc(*len + 1);
    memcpy(text, v->u.text, *len);
  }
  text[*len] = 0;
  return text;
}

/* ---- Values ---- */

FUNCTION(add) {
  UNUSED;
  return give(result, puy_int(args[0].u.i + args[1].u.i));
}

FUNCTION(nine) {
  int64_t sum = 0;
  uint32_t i;
  UNUSED;
  for (i = 0; i < count; i++) {
    sum = sum * 10 + args[i].u.i;
  }
  return give(result, puy_int(sum));
}

FUNCTION(half) {
  UNUSED;
  return give(result, puy_double((args[0].u.f + args[1].u.f) / 2));
}

/* "<kind> <length>" of each argument. */
FUNCTION(kinds) {
  char text[128];
  UNUSED;
  text[0] = 0;
  for (uint32_t i = 0; i < count; i++) {
    char one[32];
    snprintf(one, sizeof(one), "%s%u:%d", i == 0 ? "" : " ", args[i].kind, (int)args[i].aux);
    strcat(text, one);
  }
  return give_text(result, text);
}

/* Writes "<kind>:<length>" of `v` at `text`, then in brackets those of the values in it. */
static char *write_nested(char *text, const PuyValue *v) {
  uint64_t i;
  text += sprintf(text, "%u:%d", v->kind, (int)v->aux);
  if ((v->kind == PUY_ARRAY || v->kind == PUY_RECORD) && v->aux != 0) {
    for (i = 0; i < v->aux; i++) {
      *text++ = i == 0 ? '[' : ' ';
      text = write_nested(text, &v->u.items[i]);
    }
    *text++ = ']';
  }
  *text = 0;
  return text;
}

FUNCTION(nested_kinds) {
  char text[1024], *end = text;
  UNUSED;
  for (uint32_t i = 0; i < count; i++) {
    if (i != 0) {
      *end++ = ' ';
    }
    end = write_nested(end, &args[i]);
  }
  return give_text(result, text);
}

/* The argument itself: the runtime copies what it points at. */
FUNCTION(echo) {
  UNUSED;
  return give(result, args[0]);
}

FUNCTION(repeated) {
  uint8_t *out = core->result_buffer(result, PUY_BYTES, (uint64_t)args[1].u.i);
  UNUSED;
  if (out == 0) {
    PuyStr class_name = PUY_STR("EDemoError");
    PuyStr message = PUY_STR("the count is too large");
    return puy_raise(core, result, class_name, message);
  }
  memset(out, (int)args[0].u.i, (size_t)args[1].u.i);
  return PUY_OK;
}

FUNCTION(greeting) {
  static const uint16_t WIDE[] = {0x3042, 0xD83D, 0xDE00, 0xD800};
  UNUSED;
  if (args[0].u.i != 0) {
    memcpy(core->result_buffer(result, PUY_UTF16, 4), WIDE, sizeof(WIDE));
  } else {
    memcpy(core->result_buffer(result, PUY_ASCII, 5), "hello", 5);
  }
  return PUY_OK;
}

/* Reversed, X negated; the field `Name` of a record named "drop" gets its default value. */
FUNCTION(mirror) {
  uint64_t n = args[0].aux;
  PuyValue *values = malloc((3 * n + 1) * sizeof(PuyValue));
  UNUSED;
  for (uint64_t i = 0; i < n; i++) {
    const PuyValue *point = args[0].u.items[n - 1 - i].u.items;
    PuyValue *fields = values + n + 2 * i;
    fields[0] = puy_double(-point[0].u.f);
    fields[1] = point[1];
    if (point[1].kind == PUY_ASCII && point[1].aux == 4 && !memcmp(point[1].u.text, "drop", 4)) {
      fields[1].kind = PUY_NOTHING;
    }
    values[i] = puy_items(PUY_RECORD, fields, 2);
  }
  give(result, puy_items(PUY_ARRAY, values, n));
  free(values);
  return PUY_OK;
}

/* ---- Arrays of numbers ---- */

/* Numbers one by one, as the runtime took them before it had kinds for whole arrays. */
FUNCTION(one_by_one) {
  PuyValue items[3];
  UNUSED;
  items[0] = puy_int(-1);
  items[1] = puy_int(INT32_MAX);
  items[2] = puy_int(3);
  return give(result, puy_items(PUY_ARRAY, items, 3));
}

/* Whether the same array given twice is at the same place: not when each was copied. */
FUNCTION(in_place) {
  UNUSED;
  return give(result, puy_int(args[0].u.int32s == args[1].u.int32s && args[0].aux == 3 &&
                              args[0].u.int32s[2] == 30 && args[1].u.int32s[2] == 30));
}

/* Each row reversed. */
FUNCTION(rows) {
  uint64_t n = args[0].aux, i, k, used = 0;
  PuyValue out[4];
  int32_t numbers[16];
  UNUSED;
  if (args[0].kind != PUY_ARRAY || n > 4) {
    return give(result, puy_nil());
  }
  for (i = 0; i < n; i++) {
    const PuyValue *row = &args[0].u.items[i];
    if (row->kind != PUY_INT32S || used + row->aux > 16) {
      return give(result, puy_nil());
    }
    for (k = 0; k < row->aux; k++) {
      numbers[used + k] = row->u.int32s[row->aux - 1 - k];
    }
    out[i] = puy_int32s(numbers + used, row->aux);
    used += row->aux;
  }
  return give(result, puy_items(PUY_ARRAY, out, n));
}

/* The numbers 1 and 65535 in kinds that fit the declaration and in wrong ones. */
FUNCTION(bad_numbers) {
  static const int32_t OUTSIDE[] = {1, 70000};
  static const uint32_t WORDS[] = {1, 65535};
  static const int64_t LONGS[] = {1, 65535};
  static const float REALS[] = {1.5f};
  PuyValue v = puy_uint32s(WORDS, 2);
  UNUSED;
  switch (args[0].u.i) {
    case 0: return give(result, v);
    case 1: return give(result, puy_int64s(LONGS, 2));
    case 2: return give(result, puy_int32s(0, 0));
    case 3: return give(result, puy_int32s(OUTSIDE, 2));
    case 4: return give(result, puy_int32s(0, 3));
    case 5: v = puy_int64s(LONGS, 1); v.u.bytes += 4; return give(result, v);
    case 6: v.flags = 1; return give(result, v);
    case 7: return give(result, puy_singles(REALS, 1));
    /* There are no buffers of numbers */
    default: return core->result_buffer(result, PUY_UINT32S, 1) == 0 ? give(result, v) : PUY_FATAL;
  }
}

/* What a result shows of an array of numbers, put in the same result again. */
FUNCTION(reread_numbers) {
  static const int32_t NUMBERS[] = {4, -5};
  const PuyOutcome *read;
  UNUSED;
  give(result, puy_int32s(NUMBERS, 2));
  read = core->result_read(result);
  if (read->value.kind != PUY_INT32S || read->value.aux != 2 || read->value.u.int32s == NUMBERS) {
    return PUY_FATAL;
  }
  return give(result, read->value);
}

/* Reads results back, and puts a part of what a result holds in the same result. */
FUNCTION(reread) {
  PuyResult *own = core->result_new(isolate);
  const PuyOutcome *read;
  PuyValue items[2];
  PuyError e;
  int ok;
  UNUSED;
  read = core->result_read(own);
  ok = read->value.kind == PUY_NOTHING && read->error == 0;
  memcpy(core->result_buffer(own, PUY_UTF8, 2), "ab", 2);
  read = core->result_read(own);
  ok = ok && read->value.kind == PUY_UTF8 && !memcmp(read->value.u.text, "ab", 2);
  memset(&e, 0, sizeof(e));
  e.size = sizeof(e);
  e.extra = PUY_EXTRA_HOST;
  e.class_name = str("EInOutError");
  e.message = str("lost");
  e.code = 7;
  e.io_kind = 3;
  core->result_error(own, &e);
  core->result_error(own, core->result_read(own)->error);
  read = core->result_read(own);
  ok = ok && read->value.kind == PUY_NOTHING && read->error->extra == PUY_EXTRA_HOST &&
       read->error->code == 7 && read->error->io_kind == 3 && read->error->message.len == 4;
  items[0] = puy_int(1);
  items[1] = puy_utf8("inner", 5);
  give(own, puy_items(PUY_ARRAY, items, 2));
  core->result_value(own, &core->result_read(own)->value.u.items[1]);
  if (ok) {
    core->result_value(result, &core->result_read(own)->value);
  } else {
    give_text(result, "wrong");
  }
  core->result_free(own);
  return PUY_OK;
}

/* What fits in `Capacity` bytes, and the length of the whole. */
FUNCTION(truncated) {
  char out[64], text[96];
  uint64_t len;
  UNUSED;
  memset(out, '.', sizeof(out));
  len = core->utf16_to_utf8(args[0].u.units, args[0].aux, out, (uint64_t)args[1].u.i);
  snprintf(text, sizeof(text), "%.8s %d", out, (int)len);
  return give_text(result, text);
}

FUNCTION(touch) {
  UNUSED;
  return PUY_OK;
}

/* ---- Exceptions ---- */

FUNCTION(fail) {
  PuyError e;
  UNUSED;
  memset(&e, 0, sizeof(e));
  e.size = sizeof(e);
  e.message = str("from C: \xE3\x81\x82");
  switch (args[0].u.i) {
    case 0:
      e.class_name = str("EDemoError");
      break;
    case 1:
      e.class_name = str("EInOutError");
      e.extra = PUY_EXTRA_CODE;
      e.code = 42;
      break;
    case 2:
      e.class_name = str("EConvertError");
      e.extra = PUY_EXTRA_VALUE;
      e.value = str("4x");
      break;
    case 3:
      e.class_name = str("EInOutError");
      e.extra = PUY_EXTRA_HOST;
      e.code = 2;
      e.io_kind = 1;
      break;
    case 4:
      /* A structure of an older, shorter revision: the fields after the message are absent */
      e.class_name = str("EConvertError");
      e.extra = PUY_EXTRA_VALUE;
      e.value = str("not read");
      e.size = offsetof(PuyError, value);
      break;
    case 5:
      core->result_error(result, &e);
      return PUY_FATAL;
    default:
      e.class_name = str("ENoSuchClass");
  }
  core->result_error(result, &e);
  /* A value put before the error is replaced by it */
  return PUY_RAISE;
}

/* What a function must not do. */
FUNCTION(bad) {
  PuyValue v = puy_int(1);
  PuyError e;
  PuyValue self = puy_nil();
  UNUSED;
  memset(&e, 0, sizeof(e));
  e.size = sizeof(e);
  switch (args[0].u.i) {
    case 0: return PUY_OK;
    case 1: return PUY_RAISE;
    case 2: return PUY_FATAL;
    case 3: return PUY_RERAISE;
    case 4: return PUY_REFUSED;
    case 5: return 99;
    case 6: return PUY_PENDING;
    case 7: return give(result, puy_utf8("\xFF", 1));
    case 8: v = puy_utf8("\x80", 1); v.kind = PUY_ASCII; return give(result, v);
    case 9: v.flags = 1; return give(result, v);
    case 10: v.kind = 77; return give(result, v);
    case 11: return give(result, puy_utf8(0, 3));
    case 12: self = puy_items(PUY_ARRAY, &self, 1); return give(result, self);
    case 13: v = puy_double(1.5); return give(result, v);
    case 14: e.message = str("\xFF"); core->result_error(result, &e); return PUY_RAISE;
    case 15: e.extra = 9; core->result_error(result, &e); return PUY_RAISE;
    /* Wrong whatever the function returns */
    case 16: v.kind = 77; core->result_value(result, &v); return PUY_HALT;
    case 17: core->result_error(result, &e); return PUY_OK;
    case 18: return give(result, puy_ref(5));
    case 19: *(char *)core->result_buffer(result, PUY_ASCII, 1) = (char)0x80; return PUY_OK;
    case 20: return give(result, puy_int(INT64_C(5000000000)));
    case 21: core->result_value(result, 0); return PUY_OK;
    default: return core->result_buffer(result, PUY_INT, 1) == 0 ? give(result, v) : PUY_FATAL;
  }
}

FUNCTION(bad_procedure) {
  UNUSED;
  return give(result, puy_int(1));
}

FUNCTION(stop) {
  UNUSED;
  return PUY_HALT;
}

/* ---- The runtime's functions ---- */

FUNCTION(env) {
  uint64_t len;
  char *name = utf8_of(&args[0], &len);
  PuyStr s = {name, len};
  PuyStatus status = core->env_get(isolate, &s, result);
  UNUSED;
  free(name);
  if (status == PUY_OK && core->result_read(result)->value.kind == PUY_NIL) {
    return give_text(result, "(not set)");
  }
  return status;
}

/* An empty value removes the variable. */
FUNCTION(put_env) {
  uint64_t name_len, value_len;
  char *name = utf8_of(&args[0], &name_len);
  char *value = utf8_of(&args[1], &value_len);
  PuyStr n = {name, name_len}, v = {value, value_len};
  PuyStatus status = core->env_set(isolate, &n, value_len == 0 ? 0 : &v, result);
  UNUSED;
  free(name);
  free(value);
  return status;
}

FUNCTION(env_has) {
  const PuyValue *list;
  PuyResult *vars = core->result_new(isolate);
  int64_t found = 0;
  UNUSED;
  if (core->env_list(isolate, vars) != PUY_OK) {
    core->result_free(vars);
    return PUY_FATAL;
  }
  list = &core->result_read(vars)->value;
  for (uint64_t i = 0; i < list->aux; i++) {
    const PuyValue *name = &list->u.items[i].u.items[0];
    found |= name->aux == args[0].aux && !memcmp(name->u.text, args[0].u.text, name->aux);
  }
  core->result_free(vars);
  return give(result, puy_int(found));
}

FUNCTION(clock_now) {
  int64_t nanos = 0;
  UNUSED;
  if (!core->wall_clock(isolate, &nanos)) {
    nanos = -1;
  }
  return give(result, puy_int(nanos));
}

FUNCTION(random_differs) {
  uint8_t a[16], b[16];
  PuyStatus status = core->random_fill(isolate, a, sizeof(a), result);
  UNUSED;
  if (status == PUY_OK) {
    status = core->random_fill(isolate, b, sizeof(b), result);
  }
  return status == PUY_OK ? give(result, puy_int(memcmp(a, b, sizeof(a)) != 0)) : status;
}

/* 1 when the blocks are as chapter 7 says. */
FUNCTION(memory) {
  uint8_t *p = core->mem_alloc(100, 64);
  int ok = (uintptr_t)p % 64 == 0;
  uint8_t *none = core->mem_alloc(0, 8);
  UNUSED;
  memset(p, 7, 100);
  p = core->mem_realloc(p, 100, 64, 100000);
  ok = ok && (uintptr_t)p % 64 == 0 && p[0] == 7 && p[99] == 7;
  p = core->mem_realloc(p, 100000, 64, 0);
  ok = ok && p != 0 && none != 0;
  p = core->mem_realloc(p, 0, 64, 10);
  p[9] = 1;
  /* More than any system has, and more than an allocation can be: the block stays as it was */
  ok = ok && core->mem_try_alloc((uint64_t)1 << 62, 8) == 0 && core->mem_try_alloc(~(uint64_t)0, 8) == 0;
  ok = ok && core->mem_try_realloc(p, 10, 64, (uint64_t)1 << 62) == 0 && p[9] == 1;
  p = core->mem_try_realloc(p, 10, 64, 100000);
  ok = ok && p != 0 && (uintptr_t)p % 64 == 0 && p[9] == 1;
  core->mem_free(p, 100000, 64);
  p = core->mem_try_alloc(100, 64);
  ok = ok && p != 0 && (uintptr_t)p % 64 == 0;
  core->mem_free(p, 100, 64);
  ok = ok && core->mem_try_alloc(0, 8) != 0;
  core->mem_free(none, 0, 8);
  core->mem_free(0, 10, 8);
  return give(result, puy_int(ok));
}

/* `call` in a function that does not say it calls back. */
FUNCTION(refused_call) {
  UNUSED;
  return give(result, puy_int(core->call(isolate, 1, 0, 0, result)));
}

/* ---- Waits ---- */

typedef struct Job {
  int left;
  /* What `poll` ends with: 0 the value `answer`, 1 an exception, 2 the variable `text` */
  int ends_with;
  int64_t answer;
  char *text;
  /* Shared with the thread, which may outlive the wait */
  struct Shared *shared;
} Job;

typedef struct Shared {
  atomic_int users, done;
  int millis;
  PuyWaker waker;
} Shared;

static void shared_drop(Shared *s) {
  if (atomic_fetch_sub(&s->users, 1) == 1) {
    free(s);
  }
}

static void *thread_main(void *data) {
  Shared *s = data;
  struct timespec t = {s->millis / 1000, (s->millis % 1000) * 1000000L};
  nanosleep(&t, 0);
  atomic_store(&s->done, 1);
  s->waker.functions->wake(s->waker.data);
  s->waker.functions->drop(s->waker.data);
  shared_drop(s);
  return 0;
}

static PuyStatus job_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                          PuyResult *result) {
  Job *job = state;
  if (job->shared != 0) {
    Shared *s = job->shared;
    if (job->left > 0) {
      pthread_t thread;
      job->left = 0;
      s->waker.functions = waker->functions;
      s->waker.data = waker->functions->clone(waker->data);
      atomic_fetch_add(&s->users, 1);
      if (pthread_create(&thread, 0, thread_main, s) != 0) {
        abort();
      }
      pthread_detach(thread);
    }
    if (!atomic_load(&s->done)) {
      return PUY_PENDING;
    }
  } else if (job->left > 0) {
    void *copy = waker->functions->clone(waker->data);
    job->left--;
    waker->functions->wake(copy);
    waker->functions->drop(copy);
    return PUY_PENDING;
  }
  switch (job->ends_with) {
    case 1:
      return puy_raise(core, result, str("EDemoError"), str("from a wait"));
    case 2: {
      /* The runtime's functions see the isolate from `poll` too */
      PuyStr name = str(job->text);
      int64_t nanos;
      return core->wall_clock(isolate, &nanos) ? core->env_get(isolate, &name, result)
                                               : PUY_FATAL;
    }
    case 3:
      return give_text(result, "done");
    case 4: {
      PuyWait w = {sizeof(w), 0, 0, job_poll, 0, 0};
      core->result_wait(result, &w);
      return PUY_PENDING;
    }
    default:
      return give(result, puy_int(job->answer));
  }
}

static void job_drop(PuyIsolate *isolate, void *state) {
  Job *job = state;
  int64_t nanos;
  atomic_fetch_add(&drops, 1);
  /* No function runs here, but the runtime's functions are there all the same */
  if (!core->wall_clock(isolate, &nanos)) {
    abort();
  }
  if (job->shared != 0) {
    shared_drop(job->shared);
  }
  free(job->text);
  free(job);
}

static void job_abandoned(PuyIsolate *isolate, void *state) {
  (void)isolate;
  (void)state;
  atomic_fetch_add(&abandons, 1);
}

static Job *job_new(int left, int ends_with, int64_t answer) {
  Job *job = calloc(1, sizeof(Job));
  job->left = left;
  job->ends_with = ends_with;
  job->answer = answer;
  return job;
}

static PuyWait wait_of(Job *job) {
  PuyWait w = {sizeof(w), 0, job, job_poll, job_drop, job_abandoned};
  return w;
}

static PuyStatus wait_for(PuyResult *result, Job *job) {
  PuyWait w = wait_of(job);
  core->result_wait(result, &w);
  return PUY_PENDING;
}

FUNCTION(count_down) {
  UNUSED;
  return wait_for(result, job_new((int)args[0].u.i, 3, 0));
}

FUNCTION(on_thread) {
  Job *job = job_new(1, 0, args[0].u.i);
  UNUSED;
  job->shared = calloc(1, sizeof(Shared));
  atomic_init(&job->shared->users, 1);
  job->shared->millis = (int)args[0].u.i;
  return wait_for(result, job);
}

FUNCTION(later_fail) {
  UNUSED;
  return wait_for(result, job_new(1, 1, 0));
}

FUNCTION(poll_env) {
  uint64_t len;
  Job *job = job_new(1, 2, 0);
  UNUSED;
  job->text = utf8_of(&args[0], &len);
  return wait_for(result, job);
}

/* `WaitDrop`, `WaitDetach` and `WaitComplete`, which differ in the registration table. */
FUNCTION(wait_polls) {
  UNUSED;
  return wait_for(result, job_new((int)args[0].u.i, 0, args[0].u.i));
}

FUNCTION(bad_wait) {
  Job *job = job_new(0, 0, 0);
  PuyWait w = wait_of(job);
  UNUSED;
  switch (args[0].u.i) {
    case 0:
      w.poll = 0;
      break;
    case 1:
      w.drop = 0;
      free(job);
      break;
    case 2:
      /* A wait in the result of `poll` */
      job->ends_with = 4;
      break;
    case 3:
      /* A wait that a value replaces: dropped, not polled */
      core->result_wait(result, &w);
      return give(result, puy_int(3));
    case 4:
      core->result_wait(result, &w);
      return PUY_OK;
    case 5:
      w.reserved = 1;
      break;
    default: {
      /* A wait put in a result of the extension's own, which is freed */
      PuyResult *own = core->result_new(isolate);
      core->result_wait(own, &w);
      core->result_free(own);
      return give(result, puy_int(atomic_load(&drops)));
    }
  }
  core->result_wait(result, &w);
  return PUY_PENDING;
}

FUNCTION(report) {
  char text[64];
  UNUSED;
  snprintf(text, sizeof(text), "dropped %d, abandoned %d", atomic_load(&drops),
           atomic_load(&abandons));
  return give_text(result, text);
}

/* ---- Isolates ---- */

typedef struct Data {
  int64_t calls;
  /* A result of the extension's own that `isolate_end` frees */
  PuyResult *kept;
} Data;

/* How often it was called in this isolate. */
FUNCTION(calls) {
  Data *data = isolate->data;
  UNUSED;
  return give(result, puy_int(++data->calls));
}

/* Leaves a wait in a result until the isolate ends. */
FUNCTION(keep) {
  Data *data = isolate->data;
  PuyWait w = wait_of(job_new(0, 0, 0));
  UNUSED;
  data->kept = core->result_new(isolate);
  core->result_wait(data->kept, &w);
  return PUY_OK;
}

/* A procedure that goes on after a failure of the runtime. */
FUNCTION(ignored) {
  PuyStr name = PUY_STR("A=B");
  UNUSED;
  return core->env_set(isolate, &name, 0, result) == PUY_RAISE ? PUY_OK : PUY_FATAL;
}

FUNCTION(ends_so_far) {
  UNUSED;
  return give(result, puy_int(atomic_load(&ends)));
}

static void *isolate_start(PuyIsolate *isolate) {
  int64_t nanos;
  /* The runtime's functions are there already */
  if (!core->wall_clock(isolate, &nanos)) {
    abort();
  }
  return calloc(1, sizeof(Data));
}

static void isolate_end(PuyIsolate *isolate) {
  core->result_free(((Data *)isolate->data)->kept);
  atomic_fetch_add(&ends, 1);
  free(isolate->data);
}

/* ---- The registration table ---- */

#define COUNT(array) ((uint32_t)(sizeof(array) / sizeof((array)[0])))
#define DEF(name, call) {PUY_STR(name), call, 0, PUY_CANCEL_DROP}
#define CALLS_BACK(name, call) {PUY_STR(name), call, PUY_CALLS_BACK, PUY_CANCEL_DROP}
#define WAITS(name, call, cancel) {PUY_STR(name), call, PUY_SUSPENDS, cancel}

static const PuyTableUse TABLES[] = {{PUY_STR(PUY_CORE_NAME), PUY_CORE_REVISION, 0}};

static const PuyFunctionDef FUNCTIONS[] = {
    DEF("Add", add),
    DEF("Nine", nine),
    DEF("Half", half),
    DEF("Kinds", kinds),
    DEF("Echo", echo),
    DEF("EchoUtf8", echo),
    DEF("Repeated", repeated),
    DEF("Greeting", greeting),
    DEF("Mirror", mirror),
    DEF("NumberKinds", kinds),
    DEF("EchoIntegers", echo),
    DEF("EchoCardinals", echo),
    DEF("EchoUInt64s", echo),
    DEF("EchoSingles", echo),
    DEF("EchoDoubles", echo),
    DEF("Widened", echo),
    DEF("OneByOne", one_by_one),
    DEF("InPlace", in_place),
    CALLS_BACK("InPlaceCallsBack", in_place),
    DEF("RangeKinds", kinds),
    CALLS_BACK("CopiedKinds", kinds),
    CALLS_BACK("CopiedCardinals", echo),
    CALLS_BACK("CopiedUInt64s", echo),
    CALLS_BACK("CopiedSingles", echo),
    CALLS_BACK("CopiedDoubles", echo),
    DEF("Rows", rows),
    DEF("RowKinds", nested_kinds),
    DEF("SeriesKinds", nested_kinds),
    DEF("OuterKinds", nested_kinds),
    CALLS_BACK("OuterKindsCallsBack", nested_kinds),
    DEF("EchoOuter", echo),
    DEF("BadNumbers", bad_numbers),
    DEF("RereadNumbers", reread_numbers),
    DEF("Reread", reread),
    DEF("Truncated", truncated),
    DEF("Touch", touch),
    DEF("Fail", fail),
    DEF("Bad", bad),
    DEF("BadProcedure", bad_procedure),
    WAITS("BadWait", bad_wait, PUY_CANCEL_DROP),
    DEF("Stop", stop),
    DEF("Env", env),
    DEF("PutEnv", put_env),
    DEF("EnvHas", env_has),
    DEF("Clock", clock_now),
    DEF("RandomDiffers", random_differs),
    DEF("Memory", memory),
    DEF("RefusedCall", refused_call),
    WAITS("CountDown", count_down, PUY_CANCEL_DROP),
    WAITS("OnThread", on_thread, PUY_CANCEL_DROP),
    WAITS("LaterFail", later_fail, PUY_CANCEL_DROP),
    WAITS("PollEnv", poll_env, PUY_CANCEL_DROP),
    WAITS("WaitDrop", wait_polls, PUY_CANCEL_DROP),
    WAITS("WaitDetach", wait_polls, PUY_CANCEL_DETACH),
    WAITS("WaitComplete", wait_polls, PUY_CANCEL_COMPLETE),
    DEF("Report", report),
    DEF("Calls", calls),
    DEF("Keep", keep),
    DEF("Ignored", ignored),
    DEF("Ends", ends_so_far),
};

static PuyUnit unit = {
    PUY_STR("Demo.C"), {SOURCE, sizeof(SOURCE) - 1}, 0, FUNCTIONS, 0, 0, COUNT(FUNCTIONS), 0, 0, 0,
};

static const PuyExtension EXTENSION = {
    sizeof(PuyExtension),   sizeof(PuyTableUse), TABLES,        COUNT(TABLES), 1, &unit,
    sizeof(PuyUnit),        sizeof(PuyFunctionDef), sizeof(PuyClassDef), 0,
    isolate_start,          isolate_end,
};

const PuyExtension *puy_extension_v0(const PuyRuntime *runtime) {
  PuyStr name = PUY_STR(PUY_CORE_NAME);
  uint64_t hash = UINT64_C(0xcbf29ce484222325);
  core = runtime->table(runtime, &name, PUY_CORE_REVISION);
  /* The runtime serves no other revision and no other table */
  if (runtime->table(runtime, &name, PUY_CORE_REVISION + 1) != 0) {
    return 0;
  }
  name.len--;
  if (runtime->table(runtime, &name, PUY_CORE_REVISION) != 0) {
    return 0;
  }
  for (size_t i = 0; i + 1 < sizeof(SOURCE); i++) {
    hash = (hash ^ (uint8_t)SOURCE[i]) * UINT64_C(0x100000001b3);
  }
  unit.fingerprint = hash;
#ifdef FATAL_AT_START
  {
    PuyStr message = PUY_STR("the extension gave up");
    core->fatal(&message);
  }
#endif
  return &EXTENSION;
}
