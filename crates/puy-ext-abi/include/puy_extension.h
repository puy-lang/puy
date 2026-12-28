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
#if defined(_MSC_VER)
#include <intrin.h>
#endif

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
/* `u.items`, `aux` values: the elements of a dynamic array. In an argument, an array of
 * ordinals (Boolean, Char and enumerations too) or of reals comes as PUY_BYTES or as one of the
 * kinds PUY_INT32S to PUY_DOUBLES instead, also in a record or another array. */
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
/* A dynamic array of numbers, `aux` elements side by side. In an argument, the kind follows from
 * the type of the elements in the declaration; a result may have any of them whose values the
 * declared type holds, but a TBytes is given as PUY_BYTES. */
/* `u.int32s`: elements of Integer or a subrange of it. */
#define PUY_INT32S 13
/* `u.uint32s`: elements of Cardinal or a subrange of it. */
#define PUY_UINT32S 14
/* `u.int64s`: elements of any other ordinal type (a distinct type or a subrange of Byte too, but
 * not those of a TBytes). UInt64 by its bits. */
#define PUY_INT64S 15
/* `u.singles`: elements of Single. */
#define PUY_SINGLES 16
/* `u.doubles`: elements of Double. */
#define PUY_DOUBLES 17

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
    const int32_t *int32s;
    const uint32_t *uint32s;
    const int64_t *int64s;
    const float *singles;
    const double *doubles;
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
#define PUY_CORE_REVISION 3

typedef struct PuyCore {
  uint32_t size;
  uint32_t revision;

  /* Memory counted as the program's. Any thread. `mem_alloc` and `mem_realloc` never return NULL:
   * running out of memory ends the process. `align` is a power of two; `mem_realloc` and
   * `mem_free` take the size and alignment the block was allocated with. A block of size 0 is not
   * to be read or written. Freeing NULL does nothing. */
  void *(*mem_alloc)(uint64_t size, uint64_t align);
  void *(*mem_realloc)(void *block, uint64_t old_size, uint64_t align, uint64_t new_size);
  void (*mem_free)(void *block, uint64_t size, uint64_t align);
  /* As `mem_alloc` and `mem_realloc`, but running out of memory returns NULL, for the extension to
   * raise `EOutOfMemory` (or do without). The block given to `mem_try_realloc` then stays as it
   * was. */
  void *(*mem_try_alloc)(uint64_t size, uint64_t align);
  void *(*mem_try_realloc)(void *block, uint64_t old_size, uint64_t align, uint64_t new_size);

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

/* ---- The function table `task` ---- */

#define PUY_TASK_NAME "task"
#define PUY_TASK_REVISION 1

/* The flags of `spawn`. */
/* The task has no parent: it inherits no deadline and no cancellation, and dropping its wait does
 * not cancel it. */
#define PUY_SPAWN_DETACHED 1

/* Work for another thread. `data` belongs to the runtime once a function took the job. */
typedef struct PuyJob {
  uint32_t size;
  uint32_t reserved;
  void *data;
  /* Does the work, once at most: on a thread of the runtime, or on that of the isolate before the
   * function that took the job returns. Of the runtime's functions it calls only those for any
   * thread. */
  void (*run)(void *data);
  /* Frees `data`, exactly once, after `run` or in its place, on either thread. May be NULL. */
  void (*drop)(void *data);
} PuyJob;

/* A thread of its own that runs the jobs put on it one after another. The runtime's own; on the
 * thread of the isolate that made it. */
typedef struct PuyLane PuyLane;

/* The functions that start work return its wait, which the extension polls in a `poll` of its own,
 * or returns as it is: `core->result_wait(result, wait); return PUY_PENDING;`. Whoever has it
 * calls its `drop` once, finished or not, which may also be after the isolate ended; the pointer is
 * valid until then. It is not polled again once it ended. `poll` is given the waker of the
 * function's own `poll`, by which the runtime sees that the task waits for this work.
 *
 * They are for functions and `poll`, and return NULL elsewhere, having done nothing. */
typedef struct PuyTask {
  uint32_t size;
  uint32_t revision;

  /* Starts a task that calls the Pascal callable value `callable`, which runs once the task that
   * called the function waits. The wait ends as `core->call` does, a failure to start included;
   * dropped before the task ended, it cancels the task. `flags`: PUY_SPAWN_... */
  const PuyWait *(*spawn)(PuyIsolate *isolate, uint64_t callable, const PuyValue *args,
                          uint32_t count, uint32_t flags);

  /* What the wait of the function running works on (a path, a host name), for the warning of a
   * long operation. Does nothing outside a function. */
  void (*set_wait_target)(PuyIsolate *isolate, const PuyStr *target);

  /* Runs the job on a thread of the runtime's pool, or at once where no other task could run
   * meanwhile. The wait ends without a value. Dropping it does not stop the job. */
  const PuyWait *(*offload)(PuyIsolate *isolate, const PuyJob *job);

  /* Makes a lane, to be given to `lane_free`. The failure to start its thread goes to `result`, as
   * with the functions of `core`; PUY_REFUSED outside a function and `poll`. */
  PuyStatus (*lane_new)(PuyIsolate *isolate, PuyLane **lane, PuyResult *result);
  /* Puts a job on the lane; the wait is as that of `offload`. Also while an instance is released
   * or a wait dropped. */
  const PuyWait *(*lane_run)(PuyLane *lane, const PuyJob *job);
  /* Lets go of the lane: its thread ends after the jobs already on it. Also after the isolate
   * ended. Does nothing with NULL. */
  void (*lane_free)(PuyLane *lane);
} PuyTask;

/* ---- The function table `file` ---- */

#define PUY_FILE_NAME "file"
#define PUY_FILE_REVISION 1

/* How `open` opens a file. The file must exist, but for PUY_FILE_CREATE, which makes it or cuts it
 * to nothing, to read and write. */
#define PUY_FILE_READ 0
#define PUY_FILE_WRITE 1
#define PUY_FILE_READ_WRITE 2
#define PUY_FILE_CREATE 3

/* Where `seek` counts from. */
#define PUY_SEEK_START 0
#define PUY_SEEK_CURRENT 1
#define PUY_SEEK_END 2

/* What a path names. */
#define PUY_KIND_FILE 0
#define PUY_KIND_DIRECTORY 1
#define PUY_KIND_SYMLINK 2
#define PUY_KIND_OTHER 3

/* The time `set_time` sets. */
#define PUY_TIME_CREATED 0
#define PUY_TIME_ACCESSED 1
#define PUY_TIME_MODIFIED 2

/* The files of the program: of the file system it installed (`TFileSystem.Install`), or else of
 * the host. The declarations of a unit that uses them say `uses System.FileSystem.Internal;`,
 * without which every operation is a fatal error.
 *
 * Each function starts an operation and returns its wait, by the rules of the waits of the table
 * `task`: for functions and `poll`, NULL elsewhere. What it is given is copied. The operation is
 * done by a task, and dropping the wait cancels it, which may leave it done in part. A failure is
 * PUY_RAISE with the class `EInOutError` or `ENotSupportedException` and PUY_EXTRA_HOST, or
 * another exception of the file system as PUY_RERAISE. The wait ends without a value where none
 * is named.
 *
 * `file` is the reference `open` gave: `retain` it to keep it. The file is closed once the last
 * reference is let go of, without telling a failure, which `close` does. */
typedef struct PuyFiles {
  uint32_t size;
  uint32_t revision;

  /* The value: a PUY_REF, the file. `mode`: PUY_FILE_... */
  const PuyWait *(*open)(PuyIsolate *isolate, const PuyStr *path, uint32_t mode);
  /* Up to `count` bytes from the position, as PUY_BYTES: none only at the end of the file, or for a
   * `count` of 0. */
  const PuyWait *(*read)(PuyIsolate *isolate, uint64_t file, uint64_t count);
  /* Writes all the bytes at the position. */
  const PuyWait *(*write)(PuyIsolate *isolate, uint64_t file, const void *bytes, uint64_t len);
  /* Moves the position. The value: the new one from the start, a PUY_INT. `origin`:
   * PUY_SEEK_... */
  const PuyWait *(*seek)(PuyIsolate *isolate, uint64_t file, int64_t offset, uint32_t origin);
  /* The value: the size of the file, a PUY_INT. */
  const PuyWait *(*file_size)(PuyIsolate *isolate, uint64_t file);
  /* Cuts the file, or extends it with zeros. The position stays. */
  const PuyWait *(*set_size)(PuyIsolate *isolate, uint64_t file, uint64_t size);
  const PuyWait *(*flush)(PuyIsolate *isolate, uint64_t file);
  /* Writes out what is left and closes the file. Closing it again does nothing. */
  const PuyWait *(*close)(PuyIsolate *isolate, uint64_t file);

  /* The contents of a file, as PUY_BYTES. */
  const PuyWait *(*read_all)(PuyIsolate *isolate, const PuyStr *path);
  /* Makes the bytes the contents of the file, which is made if there is none. */
  const PuyWait *(*write_all)(PuyIsolate *isolate, const PuyStr *path, const void *bytes,
                              uint64_t len);

  /* The attributes of a path, of what a symbolic link points to if `follow_link` is 1. The value: a
   * PUY_RECORD of the kind (PUY_KIND_...), the size, whether it is read-only (0 or 1), and the
   * times it was modified, accessed and created: PUY_INT each, a time in nanoseconds since 1970
   * in UTC, or PUY_NIL for one that is not kept. */
  const PuyWait *(*info)(PuyIsolate *isolate, const PuyStr *path, uint32_t follow_link);
  /* The entries of a directory in any order: a PUY_ARRAY of PUY_RECORD of the name (PUY_UTF8) and
   * the kind (PUY_INT). */
  const PuyWait *(*list)(PuyIsolate *isolate, const PuyStr *path);
  /* Makes a directory. If `recursive` is 1, its missing parents too, and one that exists is no
   * failure. */
  const PuyWait *(*create_dir)(PuyIsolate *isolate, const PuyStr *path, uint32_t recursive);
  /* Removes an empty directory. */
  const PuyWait *(*remove_dir)(PuyIsolate *isolate, const PuyStr *path);
  /* Removes a file, or a symbolic link itself. */
  const PuyWait *(*remove_file)(PuyIsolate *isolate, const PuyStr *path);
  const PuyWait *(*rename)(PuyIsolate *isolate, const PuyStr *path, const PuyStr *new_path);
  /* Copies the contents of a file, replacing what is at `dest`. */
  const PuyWait *(*copy)(PuyIsolate *isolate, const PuyStr *path, const PuyStr *dest);
  /* `time`: PUY_TIME_... */
  const PuyWait *(*set_time)(PuyIsolate *isolate, const PuyStr *path, uint32_t time,
                             int64_t nanos);
  const PuyWait *(*set_read_only)(PuyIsolate *isolate, const PuyStr *path, uint32_t read_only);
  /* The absolute path with every symbolic link, `.` and `..` resolved, as PUY_UTF8. */
  const PuyWait *(*canonicalize)(PuyIsolate *isolate, const PuyStr *path);
} PuyFiles;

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

static inline PuyValue puy_int32s(const int32_t *numbers, uint64_t count) {
  PuyValue v = puy_nil();
  v.kind = PUY_INT32S;
  v.u.int32s = numbers;
  v.aux = count;
  return v;
}

static inline PuyValue puy_uint32s(const uint32_t *numbers, uint64_t count) {
  PuyValue v = puy_nil();
  v.kind = PUY_UINT32S;
  v.u.uint32s = numbers;
  v.aux = count;
  return v;
}

static inline PuyValue puy_int64s(const int64_t *numbers, uint64_t count) {
  PuyValue v = puy_nil();
  v.kind = PUY_INT64S;
  v.u.int64s = numbers;
  v.aux = count;
  return v;
}

static inline PuyValue puy_singles(const float *numbers, uint64_t count) {
  PuyValue v = puy_nil();
  v.kind = PUY_SINGLES;
  v.u.singles = numbers;
  v.aux = count;
  return v;
}

static inline PuyValue puy_doubles(const double *numbers, uint64_t count) {
  PuyValue v = puy_nil();
  v.kind = PUY_DOUBLES;
  v.u.doubles = numbers;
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

/* A lock held for a few instructions at a time. */
static inline void puy_lock(volatile long *lock) {
#if defined(_MSC_VER)
  while (_InterlockedExchange(lock, 1) != 0) {
  }
#else
  while (__atomic_exchange_n(lock, 1, __ATOMIC_ACQUIRE) != 0) {
  }
#endif
}

static inline void puy_unlock(volatile long *lock) {
#if defined(_MSC_VER)
  _InterlockedExchange(lock, 0);
#else
  __atomic_store_n(lock, 0, __ATOMIC_RELEASE);
#endif
}

/* The wait for work done on a thread of the extension's own:
 *
 *   PuyCompletion *c = puy_completion_new(core, data, finish, free_data);
 *   PuyWait wait = puy_completion_wait(c);
 *   ... start the thread, which works on `data` and then calls puy_completion_done(c) ...
 *   core->result_wait(result, &wait);
 *   return PUY_PENDING;
 */
typedef struct PuyCompletion PuyCompletion;
struct PuyCompletion {
  const PuyCore *core;
  void *data;
  PuyStatus (*finish)(PuyIsolate *isolate, void *data, PuyResult *result);
  void (*free_data)(void *data);
  /* The fields below are read and written under the lock. `functions` is NULL without a waker. */
  PuyWaker waker;
  volatile long lock;
  int done;
  /* The wait and the thread. */
  int users;
};

/* `finish` is called on the thread of the isolate after puy_completion_done, unless the wait was
 * dropped: it puts the outcome in the result as a function does, and returns its status.
 * `free_data` (may be NULL) is called once neither the wait nor the thread needs `data`, on the
 * thread of the last of them. */
static inline PuyCompletion *puy_completion_new(
    const PuyCore *core, void *data,
    PuyStatus (*finish)(PuyIsolate *isolate, void *data, PuyResult *result),
    void (*free_data)(void *data)) {
  PuyCompletion *c = (PuyCompletion *)core->mem_alloc(sizeof(PuyCompletion), 8);
  c->core = core;
  c->data = data;
  c->finish = finish;
  c->free_data = free_data;
  c->waker.data = 0;
  c->waker.functions = 0;
  c->lock = 0;
  c->done = 0;
  c->users = 2;
  return c;
}

/* Replaces the waker, and lets go of the one before. Returns whether the work is done, with the
 * waker then let go of too. */
static inline int puy_completion_swap(PuyCompletion *c, PuyWaker waker) {
  PuyWaker old;
  int done;
  puy_lock(&c->lock);
  done = c->done;
  old = c->waker;
  c->waker = waker;
  if (done) {
    c->waker.functions = 0;
  }
  puy_unlock(&c->lock);
  if (old.functions != 0) {
    old.functions->drop(old.data);
  }
  if (done && waker.functions != 0) {
    waker.functions->drop(waker.data);
  }
  return done;
}

static inline void puy_completion_release(PuyCompletion *c) {
  int users;
  puy_lock(&c->lock);
  users = --c->users;
  puy_unlock(&c->lock);
  if (users == 0) {
    if (c->free_data != 0) {
      c->free_data(c->data);
    }
    c->core->mem_free(c, sizeof(PuyCompletion), 8);
  }
}

static inline PuyStatus puy_completion_poll(PuyIsolate *isolate, void *state,
                                            const PuyWaker *waker, PuyResult *result) {
  PuyCompletion *c = (PuyCompletion *)state;
  PuyWaker copy;
  copy.data = waker->functions->clone(waker->data);
  copy.functions = waker->functions;
  return puy_completion_swap(c, copy) ? c->finish(isolate, c->data, result) : PUY_PENDING;
}

static inline void puy_completion_drop(PuyIsolate *isolate, void *state) {
  PuyWaker none;
  (void)isolate;
  none.data = 0;
  none.functions = 0;
  puy_completion_swap((PuyCompletion *)state, none);
  puy_completion_release((PuyCompletion *)state);
}

/* The wait to put in a result, once. */
static inline PuyWait puy_completion_wait(PuyCompletion *c) {
  PuyWait w;
  w.size = (uint32_t)sizeof(w);
  w.reserved = 0;
  w.state = c;
  w.poll = puy_completion_poll;
  w.drop = puy_completion_drop;
  w.abandoned = 0;
  return w;
}

/* The work is done: `finish` is called next. To be called once for each PuyCompletion, whatever
 * became of the wait; `c` and its data are not the caller's any more. Any thread. */
static inline void puy_completion_done(PuyCompletion *c) {
  PuyWaker waker;
  puy_lock(&c->lock);
  c->done = 1;
  waker = c->waker;
  c->waker.functions = 0;
  puy_unlock(&c->lock);
  if (waker.functions != 0) {
    waker.functions->wake(waker.data);
    waker.functions->drop(waker.data);
  }
  puy_completion_release(c);
}

#ifdef __cplusplus
}
#endif

#endif
