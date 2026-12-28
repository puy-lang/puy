program ForInSortedCtor;

// `for..in` over a constructor with a declared loop variable. Puy reads it as an array
// (types.md chapter 5), FPC and Delphi as a set (ascending, no duplicates), so the elements here
// are ascending and distinct; the order and duplicates are in golden/ (for_in_ctor).

var
  C: Char;
  I: Integer;
begin
  for C in ['a', 'c', 'x'] do
    Write(C, ' ');
  WriteLn;
  for I in [1, 2, 30] do
    Write(I, ' ');
  WriteLn;
  for I in [] do
    WriteLn('never');
end.
