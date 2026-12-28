/*
 * Registration tables `tests/c_abi.rs` loads: a good one, whose unit has no source, and with
 * BROKEN one that breaks the rule of that number (docs/spec/c-abi.md 3.2).
 */
#ifndef BROKEN
#define BROKEN 0
#endif
#if BROKEN == 1
/* A library without the entry point */
#define puy_extension_v0 another_function
#endif

#include "puy_extension.h"

/* `bad` in the table of the number `n`, `good` in the others. */
#define IN(n, bad, good) (BROKEN == (n) ? (bad) : (good))

static PuyStatus body(PuyIsolate *isolate, const PuyValue *args, uint32_t count,
                      PuyResult *result) {
  (void)isolate, (void)args, (void)count, (void)result;
  return PUY_OK;
}

static PuyStr str(const char *text) {
  PuyStr s = {text, 0};
  while (text[s.len] != 0) {
    s.len++;
  }
  return s;
}

/* An entry of a later revision, with a field the runtime does not know. */
typedef struct LongFunctionDef {
  PuyFunctionDef def;
  uint64_t later;
} LongFunctionDef;

static PuyTableUse tables[2];
static LongFunctionDef functions[2];
static PuyClassDef classes[1];
static PuyUnit units[2];
static PuyStr capabilities[1];
static PuyExtension extension;

const PuyExtension *puy_extension_v0(const PuyRuntime *runtime) {
  (void)runtime;
  if (BROKEN == 2) {
    return 0;
  }
  tables[0].name = str(IN(3, "other", PUY_CORE_NAME));
  tables[0].revision = IN(4, PUY_CORE_REVISION + 1, IN(26, PUY_CORE_REVISION - 1,
                                                     PUY_CORE_REVISION));
  tables[0].reserved = IN(5, 1, 0);

  functions[0].def.name = str(IN(6, "", IN(7, "\xFF", "One")));
  functions[0].def.call = IN(8, 0, body);
  functions[0].def.flags = IN(9, 64, IN(10, PUY_CALLS_BACK, 0));
  functions[0].def.cancel = IN(11, 3, IN(12, PUY_CANCEL_DETACH, 0));
  functions[0].later = 99;
  functions[1].def.name = str(IN(13, "ONE", "Two"));
  functions[1].def.call = body;
  functions[1].later = 99;

  classes[0].name = str("TThing");
  classes[0].flags = IN(14, 8, 0);

  capabilities[0] = str("fs");

  units[0].name = str("Demo.Table");
  units[0].source = str(IN(15, "unit Demo.Table;", ""));
  units[0].fingerprint = 5;
  units[0].functions = &functions[0].def;
  units[0].function_count = 2;
  units[0].classes = classes;
  units[0].class_count = IN(14, 1, IN(16, 1, 0));
  units[0].capabilities = capabilities;
  units[0].capability_count = 1;
  units[0].reserved = IN(17, 1, 0);
  units[1].name = str("demo.table");

  extension.size = IN(18, 8, IN(19, 40, sizeof(extension)));
  extension.table_size = sizeof(PuyTableUse);
  extension.tables = tables;
  extension.table_count = IN(20, 0, 1);
  extension.units = IN(21, (const PuyUnit *)0, units);
  extension.unit_count = IN(22, 0, IN(23, 2, 1));
  extension.unit_size = sizeof(PuyUnit);
  extension.function_size = IN(24, 8, IN(25, sizeof(LongFunctionDef) + 4, sizeof(LongFunctionDef)));
  extension.class_size = sizeof(PuyClassDef);
  return &extension;
}
