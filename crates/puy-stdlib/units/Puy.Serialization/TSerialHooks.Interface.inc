// ===== The functions Puy.Json gives (docs/spec/stdlib/Puy.Serialization/README.md 9) =====
// A group of its own, light to read: Puy.Logging asks for them without the rest of the unit.

type
  // What SerialJsonText gave: nothing (a value of another kind), the JSON text, or why the value
  // cannot be written.
  TSerialTextKind = (stNone, stJson, stError);
  // The JSON text of the typed conversion through RTTI of a record (but TInstant and TValue), an
  // instance (but an exception), or an array of them, in one line with the default options; when
  // it cannot be written, the name of its type and the first error ('TNode (...)').
  TSerialJsonText = function(const V: TValue; out Text: string): TSerialTextKind;

var
  // Set by Puy.Json when the program has it (by the bodies of SerialRttiUseJson<T> and
  // SerialLogUseJson<T>; not meant to be set by hand). Puy.Logging writes the records
  // and instances of its fields with it.
  SerialJsonText: TSerialJsonText;

// Gives TSerialRtti the function it writes a TJSONValue with, and sets
// SerialJsonText, when the program has Puy.Json: the compiler makes the body of its
// instantiation (T is not read; empty without Puy.Json). Not meant to be called by hand.
procedure SerialRttiUseJson<T>;
// The same for the function TSerialRtti reads a TJSONValue with, apart so that a program that only
// writes has no reading. Not meant to be called by hand.
procedure SerialRttiReadJson<T>;
// SerialRttiUseJson<T> for Puy.Logging. The compiler keeps the call only in a program that can
// give a log a value SerialJsonText writes (docs/spec/units.md 6.1), so that the
// conversion weighs nothing on the others; there SerialJsonText may stay unassigned. Not meant to
// be called by hand.
procedure SerialLogUseJson<T>;
