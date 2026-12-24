/*
 * A small extension that uses the main parts of puy_extension.h. The test of the header compiles it as
 * C and as C++, and `puy-testsuite` runs it. The unit it is declared by is
 * example.pas.
 */
#include "puy_extension.h"

static const PuyCore *core;

static const PuyStr LOGGER = PUY_STR("demo.abi");

static PuyStatus raise_demo(PuyResult *result, PuyStr message) {
  PuyStr class_name = PUY_STR("EDemoError");
  return puy_raise(core, result, class_name, message);
}

/* A string argument may be UTF-16; ASCII is UTF-8 already. */
static PuyStatus utf8_length(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                             PuyResult *result) {
  PuyValue v;
  (void)isolate;
  (void)count;
  if (args[0].kind == PUY_UTF16) {
    v = puy_int((int64_t)core->utf16_to_utf8(args[0].u.units, args[0].aux, 0, 0));
  } else {
    v = puy_int((int64_t)args[0].aux);
  }
  core->result_value(result, &v);
  return PUY_OK;
}

/* The bytes go straight into the buffer of the result. */
static PuyStatus repeated(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                          PuyResult *result) {
  uint8_t *out;
  int64_t i;
  int64_t len = args[1].u.i;
  (void)isolate;
  (void)count;
  if (len < 0) {
    PuyStr message = PUY_STR("the count is negative");
    return raise_demo(result, message);
  }
  out = (uint8_t *)core->result_buffer(result, PUY_BYTES, (uint64_t)len);
  if (out == 0) {
    PuyStr message = PUY_STR("the count is too large");
    return raise_demo(result, message);
  }
  for (i = 0; i < len; i++) {
    out[i] = (uint8_t)args[0].u.i;
  }
  return PUY_OK;
}

/* An array of records: read in place, given back as nested values the runtime copies. */
static PuyStatus mirror(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                        PuyResult *result) {
  uint64_t n = args[0].aux;
  uint64_t i;
  uint64_t bytes = n * 3 * sizeof(PuyValue);
  PuyValue *values;
  PuyValue v;
  (void)isolate;
  (void)count;
  if (n == 0) {
    v = puy_items(PUY_ARRAY, 0, 0);
    core->result_value(result, &v);
    return PUY_OK;
  }
  /* The records first, then the two fields of each */
  values = (PuyValue *)core->mem_alloc(bytes, 8);
  for (i = 0; i < n; i++) {
    const PuyValue *point = args[0].u.items[i].u.items;
    PuyValue *fields = values + n + 2 * i;
    fields[0] = puy_double(-point[0].u.f);
    fields[1] = point[1];
    values[i] = puy_items(PUY_RECORD, fields, 2);
  }
  v = puy_items(PUY_ARRAY, values, n);
  core->result_value(result, &v);
  core->mem_free(values, bytes, 8);
  return PUY_OK;
}

/* A class whose instance keeps a Pascal value. */
typedef struct Counter {
  int64_t next;
  uint64_t handler;
} Counter;

static PuyStatus counter_create(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                                PuyResult *result) {
  PuyValue v;
  Counter *counter = (Counter *)core->mem_alloc(sizeof(Counter), 8);
  (void)isolate;
  (void)count;
  counter->next = args[0].u.i;
  counter->handler = 0;
  v = puy_new_object(PUY_CLASS(0, 0), counter);
  core->result_value(result, &v);
  return PUY_OK;
}

static void counter_release(PuyIsolate *isolate, void *object) {
  Counter *counter = (Counter *)object;
  if (counter->handler != 0) {
    core->release(isolate, counter->handler);
  }
  core->mem_free(counter, sizeof(Counter), 8);
}

static PuyStatus counter_connect(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                                 PuyResult *result) {
  Counter *counter = (Counter *)args[0].u.object;
  uint64_t old = counter->handler;
  (void)count;
  (void)result;
  counter->handler = args[1].kind == PUY_REF ? core->retain(isolate, args[1].u.ref) : 0;
  if (old != 0) {
    core->release(isolate, old);
  }
  return PUY_OK;
}

/* Calls back twice: once reading the outcome, once passing it on as the function's own. */
static PuyStatus counter_next(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                              PuyResult *result) {
  Counter *counter = (Counter *)args[0].u.object;
  PuyValue v = puy_int(counter->next);
  PuyResult *first;
  PuyStatus status;
  (void)count;
  counter->next++;
  if (counter->handler == 0) {
    core->result_value(result, &v);
    return PUY_OK;
  }
  first = core->result_new(isolate);
  status = core->call(isolate, counter->handler, &v, 1, first);
  v = core->result_read(first)->value;
  if (status == PUY_RERAISE) {
    /* Pass the exception object on */
    core->result_value(result, &v);
  } else if (status == PUY_RAISE) {
    core->result_error(result, core->result_read(first)->error);
  } else if (status == PUY_OK) {
    status = core->call(isolate, counter->handler, &v, 1, result);
  }
  core->result_free(first);
  return status;
}

/* A wait. A real one would hand a copy of the waker to the thread that does the work. */
static PuyStatus count_down_poll(PuyIsolate *isolate, void *state, const PuyWaker *waker,
                                 PuyResult *result) {
  int64_t *left = (int64_t *)state;
  PuyValue v;
  (void)isolate;
  if (*left > 0) {
    void *copy = waker->functions->clone(waker->data);
    (*left)--;
    waker->functions->wake(copy);
    waker->functions->drop(copy);
    return PUY_PENDING;
  }
  v = puy_utf8("done", 4);
  core->result_value(result, &v);
  return PUY_OK;
}

static void count_down_drop(PuyIsolate *isolate, void *state) {
  (void)isolate;
  core->mem_free(state, sizeof(int64_t), 8);
}

static PuyStatus count_down(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                            PuyResult *result) {
  PuyWait wait;
  int64_t *left = (int64_t *)core->mem_alloc(sizeof(int64_t), 8);
  (void)isolate;
  (void)count;
  *left = args[0].u.i;
  wait.size = (uint32_t)sizeof(wait);
  wait.reserved = 0;
  wait.state = left;
  wait.poll = count_down_poll;
  wait.drop = count_down_drop;
  wait.abandoned = 0;
  core->result_wait(result, &wait);
  return PUY_PENDING;
}

/* A runtime function whose failure is passed on, and a record of the log with fields. */
static PuyStatus home(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                      PuyResult *result) {
  PuyStr name = PUY_STR("HOME");
  PuyStatus status = core->env_get(isolate, &name, result);
  int64_t *calls = (int64_t *)isolate->data;
  (void)args;
  (void)count;
  ++*calls;
  if (core->log_enabled(isolate, PUY_LOG_DEBUG, &LOGGER)) {
    PuyStr message = PUY_STR("read the home directory");
    PuyStr calls_key = PUY_STR("calls");
    PuyStr found_key = PUY_STR("found");
    PuyLogField fields[2];
    PuyLogRecord record;
    fields[0].key = calls_key;
    fields[0].kind = PUY_FIELD_INT;
    fields[0].reserved = 0;
    fields[0].u.i = *calls;
    fields[0].len = 0;
    fields[1].key = found_key;
    fields[1].kind = PUY_FIELD_BOOL;
    fields[1].reserved = 0;
    fields[1].u.i = status == PUY_OK && core->result_read(result)->value.kind == PUY_UTF8;
    fields[1].len = 0;
    record.size = (uint32_t)sizeof(record);
    record.level = PUY_LOG_DEBUG;
    record.logger = LOGGER;
    record.message = message;
    record.fields = fields;
    record.field_count = 2;
    record.reserved = 0;
    core->log(isolate, &record);
  }
  return status;
}

static void *isolate_start(PuyIsolate *isolate) {
  int64_t *calls = (int64_t *)core->mem_alloc(sizeof(int64_t), 8);
  (void)isolate;
  *calls = 0;
  return calls;
}

static void isolate_end(PuyIsolate *isolate) {
  core->mem_free(isolate->data, sizeof(int64_t), 8);
}

#define COUNT(array) ((uint32_t)(sizeof(array) / sizeof((array)[0])))

static const PuyTableUse TABLES[] = {
    {PUY_STR(PUY_CORE_NAME), PUY_CORE_REVISION, 0},
};

static const PuyFunctionDef FUNCTIONS[] = {
    {PUY_STR("Utf8Length"), utf8_length, 0, PUY_CANCEL_DROP},
    {PUY_STR("Repeated"), repeated, 0, PUY_CANCEL_DROP},
    {PUY_STR("Mirror"), mirror, 0, PUY_CANCEL_DROP},
    {PUY_STR("TCounter.Create"), counter_create, 0, PUY_CANCEL_DROP},
    {PUY_STR("TCounter.Connect"), counter_connect, 0, PUY_CANCEL_DROP},
    {PUY_STR("TCounter.Next"), counter_next, PUY_CALLS_BACK, PUY_CANCEL_DROP},
    {PUY_STR("CountDown"), count_down, PUY_SUSPENDS, PUY_CANCEL_DROP},
    {PUY_STR("Home"), home, 0, PUY_CANCEL_DROP},
};

static const PuyClassDef CLASSES[] = {
    {PUY_STR("TCounter"), counter_release, PUY_NO_REENTRY, 0},
};

static const PuyUnit UNITS[] = {
    /* The fingerprint is that of example.pas (`puy-testsuite` checks it) */
    {PUY_STR("Demo.Abi"), {0, 0}, UINT64_C(0x5b7d1694a3a925cd), FUNCTIONS, CLASSES, 0,
     COUNT(FUNCTIONS), COUNT(CLASSES), 0, 0},
};

static const PuyExtension EXTENSION = {
    (uint32_t)sizeof(PuyExtension),
    (uint32_t)sizeof(PuyTableUse),
    TABLES,
    COUNT(TABLES),
    COUNT(UNITS),
    UNITS,
    (uint32_t)sizeof(PuyUnit),
    (uint32_t)sizeof(PuyFunctionDef),
    (uint32_t)sizeof(PuyClassDef),
    0,
    isolate_start,
    isolate_end,
};

const PuyExtension *puy_extension_v0(const PuyRuntime *runtime) {
  PuyStr name = PUY_STR(PUY_CORE_NAME);
  /* NULL for a runtime of another revision, which then refuses the library by TABLES */
  core = (const PuyCore *)runtime->table(runtime, &name, PUY_CORE_REVISION);
  return &EXTENSION;
}
