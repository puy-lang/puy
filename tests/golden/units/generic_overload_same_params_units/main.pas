program Main;

// The overloads of a unit with the same parameters are chosen by the number of type arguments
// written, qualified with the unit's name or not (generics.md 2.3, 5.4).

uses Parse;

begin
  WriteLn(F('a'));
  WriteLn(F<Integer>('b'));
  WriteLn(Parse.F('c'));
  WriteLn(Parse.F<Integer>('d'));
  WriteLn(TR.G('e'));
  WriteLn(TR.G<Byte>('f'));
end.
