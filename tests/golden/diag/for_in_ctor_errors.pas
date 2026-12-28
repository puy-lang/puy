program ForInCtorErrors;

// Diagnostics of `for..in` over an array constructor (types.md chapter 5): no element to take a
// type from (E0729), an element that is not assignment compatible (E0702 on the element), and
// only the loop variable's error when that is what failed. Other positions still need a type.

type
  TProc = reference to procedure;

function Get: TProc;
begin
  Result := nil;
end;

procedure Bad;
var
  I: Integer;
  D: 0..9;
begin
  for var X in [] do                    // E0729
    WriteLn('body');
  for var X in ['a', 'bc'] do           // E0702: Char from the first element
    WriteLn(X);
  for var X in [1, 'a', 2.5] do         // E0702 twice
    WriteLn(X);
  for I in ['a', 1] do                  // E0702
    WriteLn(I);
  for var X in ['a'..'c', 'e'] do       // E0702: a range is only for sets
    WriteLn(X);
  for I in [5, 1..3] do                 // E0702
    WriteLn(I);
  for D in [1, 20] do                   // E0714
    WriteLn(D);
  for var X in [nil, 1] do              // E0702: `nil` has no type of its own
    WriteLn('body');
  for var X in [[1], [2]] do            // E0729 for the first element only
    WriteLn('body');
  for var X in [Foo, Bar, []] do        // E0700 twice
    WriteLn(X);
  for var X in [Get] do                 // E0702: `Get` is the function itself; write `Get()`
    WriteLn('body');
  for var X in [Bad] do                 // E0725, as in `var X := Bad`
    WriteLn('body');
  for var X: TNope in ([1, []]) do      // E0700 only
    WriteLn(X);
  for var X in [Foo, ([1])] do          // E0700 only
    WriteLn('body');
  for Bad in [] do                      // E0707 only: not a variable
    WriteLn('body');
  for Undeclared in [] do               // E0700 only
    WriteLn('body');
end;

begin
  Bad;
  var A := [1, 2];                      // E0729
  WriteLn(Length([1, 2]));              // E0729
end.
