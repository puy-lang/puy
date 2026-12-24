/*
 * The C ABI between the Puy runtime and a prebuilt extension (a shared library).
 *
 * This is trial version 0: the runtime loads an extension only when the revisions of the tables
 * are equal, and the ABI may change in any release before Puy 1.0.
 *
 * The rules that hold for every declaration here:
 *
 * - Who allocates frees. Nothing passed across the boundary is freed by the other side.
 * - Text is UTF-8 with its length in bytes, without a terminating NUL, unless said otherwise. A
 *   pointer whose length or count is 0 may be NULL and is not read.
 * - Reserved fields and unused flags are 0.
 * - A structure that starts with `size` may grow at its end: a field beyond the `size` of the
 *   side that filled it in is absent.
 * - A C++ exception or a Rust panic must not cross the boundary.
 * - Functions are called on the thread of their isolate unless marked "any thread".
 *
 * Needs C99 or C++11, and a 64-bit target.
 */
#ifndef PUY_EXTENSION_H
#define PUY_EXTENSION_H

#include <stdint.h>

#if UINTPTR_MAX != UINT64_MAX
#error "puy_extension.h needs a 64-bit target"
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* ---- Text and status ---- */

/* UTF-8 text. */
typedef struct PuyStr {
  const char *data;
  uint64_t len;
} PuyStr;

/* The initializer of a PuyStr from a string literal. */
#define PUY_STR(literal) { literal, sizeof(literal) - 1 }

/* How a function ended. */
typedef int32_t PuyStatus;

/* Done; the value is in the result (none for a procedure). */
#define PUY_OK 0
/* Not done yet: a wait is in the result (from a PUY_SUSPENDS function), or goes on (from
 * `poll`). */
#define PUY_PENDING 1
/* A new exception: the result holds its PuyError. */
#define PUY_RAISE 2
/* An exception object of Pascal: the result holds a reference to it. Returning it raises the
 * same object again. */
#define PUY_RERAISE 3
/* A callback, or a task the extension started, ran `Halt`. After a callback did, the program goes
 * on ending once the function returns, whatever it returns. */
#define PUY_HALT 4
/* A fatal error: the result holds a PuyError of which only the `message` is used. The other fields
 * are valid all the same: 0 will do. The isolate ends without running `except` or `finally`. */
#define PUY_FATAL 5
/* A runtime function was called where it is not allowed, and did nothing. A function of an
 * extension must not return it. */
#define PUY_REFUSED 6

/* ---- Values ---- */

/* No value: the result of a procedure; in a record, the default value of the field. */
#define PUY_NOTHING 0
/* `nil`. */
#define PUY_NIL 1
/* `u.i`: an ordinal. UInt64 by its bits. */
#define PUY_INT 2
/* `u.f`: Single or Double. */
#define PUY_DOUBLE 3
/* `u.text`, `aux` bytes, each below 0x80: a string whose characters are all ASCII. */
#define PUY_ASCII 4
/* `u.units`, `aux` UTF-16 code units: any string. Lone surrogates are possible. */
#define PUY_UTF16 5
/* `u.text`, `aux` bytes of valid UTF-8. */
#define PUY_UTF8 6
/* `u.bytes`, `aux` bytes: TBytes. */
#define PUY_BYTES 7
/* `u.items`, `aux` values: the fields of a record in the order they are declared. */
#define PUY_RECORD 8
/* `u.items`, `aux` values: the elements of a dynamic array other than TBytes. */
#define PUY_ARRAY 9
/* An instance of a class of this library: `u.object` is the extension's pointer, `aux` the
 * reference of the instance. */
#define PUY_OBJECT 10
/* Only from the extension: a new instance holding the extension's pointer `u.object`. `aux` is
 * the class (PUY_CLASS). The pointer belongs to the runtime once it is in a result. Not inside a
 * record or an array, nor in the arguments of `call`: the pointer then stays the extension's. */
#define PUY_NEW_OBJECT 11
/* `u.ref`: a reference to any other instance, or to a callable value. */
#define PUY_REF 12

/* The class `class_index` of the unit `unit_index`, both counted from 0 in the registration
 * table. */
#define PUY_CLASS(unit_index, class_index) \
  (((uint64_t)(unit_index) << 32) | (uint64_t)(class_index))

/* A value. Its size is fixed: new kinds are added, never fields. */
typedef struct PuyValue {
  uint32_t kind;
  uint32_t flags;
  union {
    int64_t i;
    double f;
    const char *text;
    const uint16_t *units;
    const uint8_t *bytes;
    const struct PuyValue *items;
    void *object;
    uint64_t ref;
  } u;
  uint64_t aux;
} PuyValue;

/* What PuyError carries besides the class and the message. */
#define PUY_EXTRA_NONE 0
/* `code`: EInOutError.ErrorCode. */
#define PUY_EXTRA_CODE 1
/* `value`: EConvertError.Value. */
#define PUY_EXTRA_VALUE 2
/* `code` and `io_kind`: ErrorCode, and ErrorKind as an ordinal of TIOErrorKind. */
#define PUY_EXTRA_HOST 3

/* A new exception, by the name of its class. */
typedef struct PuyError {
  uint32_t size;
  uint32_t extra;
  PuyStr class_name;
  PuyStr message;
  PuyStr value;
  int64_t code;
  int64_t io_kind;
} PuyError;

/* What a result holds. */
typedef struct PuyOutcome {
  uint32_t size;
  uint32_t reserved;
  /* The value, or for PUY_RERAISE the reference to the exception object. */
  PuyValue value;
  /* The error of PUY_RAISE and PUY_FATAL, otherwise NULL. */
  const PuyError *error;
} PuyOutcome;

/* Where a function puts its outcome. The runtime's own; reached through PuyCore. The one passed to
 * a function is valid until the function returns. */
typedef struct PuyResult PuyResult;

/* An isolate as one library sees it. The pointer stays the same until `isolate_end` returns. */
typedef struct PuyIsolate {
  uint32_t size;
  uint32_t reserved;
  /* What `isolate_start` returned. */
  void *data;
} PuyIsolate;

/* ---- Waiting ---- */

/* The functions of a waker, none of them NULL. Valid until the process ends. Any thread, also after
 * the isolate ended. */
typedef struct PuyWakerFunctions {
  uint32_t size;
  uint32_t reserved;
  /* Returns the data of a copy, which has the same functions. */
  void *(*clone)(void *data);
  /* Has the wait polled again. Keeps the copy. Runs no Pascal. */
  void (*wake)(void *data);
  /* Lets go of a copy: once for each `clone`. */
  void (*drop)(void *data);
} PuyWakerFunctions;

/* Wakes the task that waits. The one passed to `poll` is valid only until `poll` returns;
 * `clone` makes one to keep. */
typedef struct PuyWaker {
  void *data;
  const PuyWakerFunctions *functions;
} PuyWaker;

/* The work a PUY_SUSPENDS function waits for. */
typedef struct PuyWait {
  uint32_t size;
  uint32_t reserved;
  void *state;
  /* Goes on with the work: PUY_PENDING after arranging for `waker` to be woken, or how the
   * function ended. Cannot call back into Pascal. */
  PuyStatus (*poll)(PuyIsolate *isolate, void *state, const PuyWaker *waker, PuyResult *result);
  /* Frees `state`. Called exactly once, whether or not the work was finished; nothing is polled
   * after it. */
  void (*drop)(PuyIsolate *isolate, void *state);
  /* The caller gave up, and the work goes on behind it with its result dropped. May be NULL. */
  void (*abandoned)(PuyIsolate *isolate, void *state);
} PuyWait;

/* ---- The registration table ---- */

/* The body of a `native` routine. `args` and all they point at are valid and must not be
 * written until the function returns; for a method the instance is args[0]. */
typedef PuyStatus (*PuyFunction)(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                                 PuyResult *result);

/* PuyFunctionDef.flags */
/* The function calls PuyCore.call. */
#define PUY_CALLS_BACK 1
/* The function may return PUY_PENDING. */
#define PUY_SUSPENDS 2
/* Its waits are left out of the warning of a long operation: it waits for a peer or an event. */
#define PUY_UNWATCHED 4

/* PuyFunctionDef.cancel: what a deadline or a cancellation does to a wait. */
/* Drops the wait. */
#define PUY_CANCEL_DROP 0
/* Lets the work go on behind, its result dropped. */
#define PUY_CANCEL_DETACH 1
/* Waits for the end of the work first. */
#define PUY_CANCEL_COMPLETE 2

typedef struct PuyFunctionDef {
  /* As the unit declares it: `Crc32`, or `TArchive.Count` for a method. */
  PuyStr name;
  PuyFunction call;
  uint32_t flags;
  uint32_t cancel;
} PuyFunctionDef;

/* PuyClassDef.flags */
/* While a call has an instance as an argument, another call with it raises EInvalidOperation. */
#define PUY_NO_REENTRY 1

typedef struct PuyClassDef {
  /* As the unit declares it: `TArchive`. */
  PuyStr name;
  /* Frees the extension's pointer once the last reference to its instance is gone. Called
   * exactly once for each PUY_NEW_OBJECT; cannot call back into Pascal. NULL when there is
   * nothing to free. */
  void (*release)(PuyIsolate *isolate, void *object);
  uint32_t flags;
  uint32_t reserved;
} PuyClassDef;

/* A unit the library implements. */
typedef struct PuyUnit {
  PuyStr name;
  /* The source of the unit (its declarations), or empty when it is a file next to the library. */
  PuyStr source;
  /* The 64-bit FNV-1a hash of the bytes of the source. */
  uint64_t fingerprint;
  const PuyFunctionDef *functions;
  const PuyClassDef *classes;
  /* The capabilities of the OS the unit uses directly: `fs`, `net`, ... */
  const PuyStr *capabilities;
  uint32_t function_count;
  uint32_t class_count;
  uint32_t capability_count;
  uint32_t reserved;
} PuyUnit;

/* A function table the library uses. */
typedef struct PuyTableUse {
  PuyStr name;
  /* The least revision it needs. */
  uint32_t revision;
  uint32_t reserved;
} PuyTableUse;

/* The registration table of a library. It and all it points at stay valid and unchanged until
 * the process ends. */
typedef struct PuyExtension {
  uint32_t size;
  /* sizeof(PuyTableUse) */
  uint32_t table_size;
  const PuyTableUse *tables;
  uint32_t table_count;
  uint32_t unit_count;
  const PuyUnit *units;
  /* sizeof(PuyUnit), sizeof(PuyFunctionDef) and sizeof(PuyClassDef) */
  uint32_t unit_size;
  uint32_t function_size;
  uint32_t class_size;
  uint32_t reserved;
  /* Called before any other function in an isolate; what it returns becomes PuyIsolate.data. May
   * be NULL. */
  void *(*isolate_start)(PuyIsolate *isolate);
  /* Called after the waits were dropped and the instances released. May be NULL. */
  void (*isolate_end)(PuyIsolate *isolate);
} PuyExtension;

/* What the runtime gives the entry point. Valid until the process ends. */
typedef struct PuyRuntime {
  uint32_t size;
  uint32_t reserved;
  /* The function table `name`, or NULL when the runtime has none that serves `revision`. Any
   * thread. */
  const void *(*table)(const struct PuyRuntime *runtime, const PuyStr *name, uint32_t revision);
} PuyRuntime;

/* The type of the entry point `puy_extension_v0`. */
typedef const PuyExtension *(*PuyEntry)(const PuyRuntime *runtime);

/* ---- The log ---- */

/* The level of a record. */
#define PUY_LOG_TRACE 0
#define PUY_LOG_DEBUG 1
#define PUY_LOG_INFO 2
#define PUY_LOG_WARN 3
#define PUY_LOG_ERROR 4

/* PuyLogField.kind */
#define PUY_FIELD_NULL 0
/* `u.i`: 0 or 1. */
#define PUY_FIELD_BOOL 1
/* `u.i` */
#define PUY_FIELD_INT 2
/* `u.n` */
#define PUY_FIELD_UINT 3
/* `u.f` */
#define PUY_FIELD_DOUBLE 4
/* `u.text`, `len` bytes of UTF-8. */
#define PUY_FIELD_TEXT 5
/* `u.fields`, `len` fields: an object in JSON, `key.inner=` in text. */
#define PUY_FIELD_GROUP 6

/* A typed value under a key. Its size is fixed. */
typedef struct PuyLogField {
  PuyStr key;
  uint32_t kind;
  uint32_t reserved;
  union {
    int64_t i;
    uint64_t n;
    double f;
    const char *text;
    const struct PuyLogField *fields;
  } u;
  uint64_t len;
} PuyLogField;

/* A record of the log. Whether it is written as text or as JSON is a setting of the program, so
 * put values in `fields` rather than in `message`. */
typedef struct PuyLogRecord {
  uint32_t size;
  uint32_t level;
  /* The name of the logger (`acme.sensor`), which the levels are set by. */
  PuyStr logger;
  PuyStr message;
  const PuyLogField *fields;
  uint32_t field_count;
  uint32_t reserved;
} PuyLogRecord;

/* ---- The function table `core` ---- */

#define PUY_CORE_NAME "core"
#define PUY_CORE_REVISION 1

typedef struct PuyCore {
  uint32_t size;
  uint32_t revision;

  /* Memory counted as the program's. Any thread. They never return NULL: running out of memory
   * ends the process. `align` is a power of two; `mem_realloc` and `mem_free` take the size and
   * alignment the block was allocated with. A block of size 0 is not to be read or written.
   * Freeing NULL does nothing. */
  void *(*mem_alloc)(uint64_t size, uint64_t align);
  void *(*mem_realloc)(void *block, uint64_t old_size, uint64_t align, uint64_t new_size);
  void (*mem_free)(void *block, uint64_t size, uint64_t align);

  /* References. `retain` returns the reference to keep, which may differ from the one given and
   * is given to `release` once. References are not to be compared. */
  uint64_t (*retain)(PuyIsolate *isolate, uint64_t ref);
  void (*release)(PuyIsolate *isolate, uint64_t ref);
  /* How many references an instance has (those of the arguments of the call are not counted), or
   * 0 when it is not counted. */
  uint32_t (*ref_count)(PuyIsolate *isolate, uint64_t ref);

  /* Calls the Pascal callable value `callable` and puts its outcome in `result`, which may be the
   * function's own: its status can then be returned as it is. Only in a PUY_CALLS_BACK function. */
  PuyStatus (*call)(PuyIsolate *isolate, uint64_t callable, const PuyValue *args, uint32_t count,
                    PuyResult *result);

  /* A result of the extension's own, to read an outcome from. To be freed before `isolate_end`
   * returns. */
  PuyResult *(*result_new)(PuyIsolate *isolate);
  void (*result_free)(PuyResult *result);
  /* What the result holds; valid until it is written again or freed. */
  const PuyOutcome *(*result_read)(const PuyResult *result);

  /* These replace what the result holds. They copy what they are given, which may be a part of
   * what the result holds. */
  void (*result_value)(PuyResult *result, const PuyValue *value);
  void (*result_error)(PuyResult *result, const PuyError *error);
  /* The wait of PUY_PENDING. Its `state` belongs to the runtime from here on. */
  void (*result_wait)(PuyResult *result, const PuyWait *wait);
  /* A buffer of zeros for the extension to fill in as the value: `len` elements of PUY_ASCII,
   * PUY_UTF16, PUY_UTF8 or PUY_BYTES. NULL only for another kind, or for a string or an array
   * too long for Pascal, not for a `len` of 0. */
  void *(*result_buffer)(PuyResult *result, uint32_t kind, uint64_t len);

  /* Writes UTF-16 as UTF-8 (a lone surrogate as U+FFFD): as many whole characters as fit in
   * `capacity` bytes. Returns the length of the whole text. Any thread. */
  uint64_t (*utf16_to_utf8)(const uint16_t *units, uint64_t count, char *out, uint64_t capacity);

  /* The time the program sees, in nanoseconds since 1970 in UTC. Returns 0 without a clock,
   * otherwise 1. */
  uint32_t (*wall_clock)(PuyIsolate *isolate, int64_t *nanos);

  /* The functions below that return a status put their failure in `result`, so that the status
   * can be returned as it is. */

  /* Fills `buffer` with random bytes fit for cryptography. */
  PuyStatus (*random_fill)(PuyIsolate *isolate, void *buffer, uint64_t len, PuyResult *result);

  /* The environment variables as the isolate sees them. The value: PUY_UTF8, or PUY_NIL when the
   * variable is not set. */
  PuyStatus (*env_get)(PuyIsolate *isolate, const PuyStr *name, PuyResult *result);
  /* Sets a variable for this isolate, or removes it when `value` is NULL. */
  PuyStatus (*env_set)(PuyIsolate *isolate, const PuyStr *name, const PuyStr *value,
                       PuyResult *result);
  /* The value: a PUY_ARRAY of PUY_RECORD of the name and the value, both PUY_UTF8. */
  PuyStatus (*env_list)(PuyIsolate *isolate, PuyResult *result);

  /* Whether a record of `level` of `logger` would be written: 0 or 1. */
  uint32_t (*log_enabled)(PuyIsolate *isolate, uint32_t level, const PuyStr *logger);
  /* Writes a record as the program's own records are written, once the function returns. */
  void (*log)(PuyIsolate *isolate, const PuyLogRecord *record);

  /* Reports a fatal error (F0001) and ends the process. Does not return. Any thread. */
  void (*fatal)(const PuyStr *message);
} PuyCore;

/* ---- The entry point ---- */

#if defined(_WIN32)
#define PUY_EXPORT __declspec(dllexport)
#else
#define PUY_EXPORT __attribute__((visibility("default")))
#endif

/* The one function a library exports. It is called once, before the first isolate starts. NULL is a
 * failure to load. */
PUY_EXPORT const PuyExtension *puy_extension_v0(const PuyRuntime *runtime);

/* ---- Helpers (not part of the ABI) ---- */

static inline PuyValue puy_nil(void) {
  PuyValue v;
  v.kind = PUY_NIL;
  v.flags = 0;
  v.u.i = 0;
  v.aux = 0;
  return v;
}

static inline PuyValue puy_int(int64_t i) {
  PuyValue v = puy_nil();
  v.kind = PUY_INT;
  v.u.i = i;
  return v;
}

static inline PuyValue puy_double(double f) {
  PuyValue v = puy_nil();
  v.kind = PUY_DOUBLE;
  v.u.f = f;
  return v;
}

static inline PuyValue puy_utf8(const char *text, uint64_t len) {
  PuyValue v = puy_nil();
  v.kind = PUY_UTF8;
  v.u.text = text;
  v.aux = len;
  return v;
}

static inline PuyValue puy_bytes(const uint8_t *bytes, uint64_t len) {
  PuyValue v = puy_nil();
  v.kind = PUY_BYTES;
  v.u.bytes = bytes;
  v.aux = len;
  return v;
}

/* PUY_RECORD or PUY_ARRAY. */
static inline PuyValue puy_items(uint32_t kind, const PuyValue *items, uint64_t count) {
  PuyValue v = puy_nil();
  v.kind = kind;
  v.u.items = items;
  v.aux = count;
  return v;
}

static inline PuyValue puy_ref(uint64_t ref) {
  PuyValue v = puy_nil();
  v.kind = PUY_REF;
  v.u.ref = ref;
  return v;
}

static inline PuyValue puy_new_object(uint64_t class_number, void *object) {
  PuyValue v = puy_nil();
  v.kind = PUY_NEW_OBJECT;
  v.u.object = object;
  v.aux = class_number;
  return v;
}

/* Puts a new exception in the result: `return puy_raise(core, result, class_name, message);`. */
static inline PuyStatus puy_raise(const PuyCore *core, PuyResult *result, PuyStr class_name,
                                  PuyStr message) {
  PuyError e;
  e.size = (uint32_t)sizeof(e);
  e.extra = PUY_EXTRA_NONE;
  e.class_name = class_name;
  e.message = message;
  e.value.data = 0;
  e.value.len = 0;
  e.code = 0;
  e.io_kind = 0;
  core->result_error(result, &e);
  return PUY_RAISE;
}

#ifdef __cplusplus
}
#endif

#endif
