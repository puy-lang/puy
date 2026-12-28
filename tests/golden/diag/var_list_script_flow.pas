// A script's `var` section with several names has no fix for E2000, since an initial value would be
// E0409; the note is the same for an anonymous type (docs/spec/semantics.md 4.4, types.md 8.3)
var A, B: Integer;
var C, D: array[0..1] of Integer;
B := A;
D := C;
WriteLn(B, D[0]);
