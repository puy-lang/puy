// puy-test: variable-dump, skip-web, stack-limit=64k
// 32 variables of a frame at most, 32 frames as in any trace, and long values cut.
program vars_limits;

procedure Many;
var
  A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15, A16, A17: Integer;
  B1, B2, B3, B4, B5, B6, B7, B8, B9, B10, B11, B12, B13, B14, B15, B16, B17: Integer;
begin
  A1 := 1;
  B17 := 0;
  A2 := A1 div B17;
  A3 := A2; A4 := A3; A5 := A4; A6 := A5; A7 := A6; A8 := A7; A9 := A8; A10 := A9; A11 := A10;
  A12 := A11; A13 := A12; A14 := A13; A15 := A14; A16 := A15; A17 := A16; B1 := A17; B2 := B1;
  B3 := B2; B4 := B3; B5 := B4; B6 := B5; B7 := B6; B8 := B7; B9 := B8; B10 := B9; B11 := B10;
  B12 := B11; B13 := B12; B14 := B13; B15 := B14; B16 := B15;
  WriteLn(B16);
end;

procedure Deep(N: Integer; const Text: string);
begin
  if N = 0 then
    Many
  else
    Deep(N - 1, Text + 'abcde');
end;

begin
  Deep(34, '');
end.
