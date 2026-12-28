// puy-test: test-ext
// An extension class without methods holds a Rust value like any other (`docs/spec/extensions.md`
// 2.2): the routines of the unit make it and read it, and the value is dropped with the last
// reference (`TCounter.Live` counts the values).
program ExtClassWithoutMethods;

uses TestExt;

procedure Use;
var
  A, B: TToken;
begin
  A := NewToken(7);
  B := A;
  WriteLn(TokenId(B), ' ', A = B, ' ', A.ClassName, ' live ', TCounter.Live);
  A := NewToken(8);
  WriteLn(TokenId(A), ' ', TokenId(B), ' live ', TCounter.Live);
  A := nil;
  WriteLn('live ', TCounter.Live);
end;

begin
  Use;
  WriteLn('after Use, live ', TCounter.Live);
end.
