unit Calc_test;

interface

implementation

uses
  Demo.Calc, Helper;

[Test]
procedure Counts;
begin
  var C := TCounter.Create;
  for var I := 1 to 3 do
    C.Next;
  Assert(C.Limit = 42);
  Assert(Id(5) = 5);
  Assert(Sum(3) = Expected + 2);
  Nothing;
end;

[Test]
procedure Names;
begin
  Assert(Name(1) = 'one!');
  Assert(Name(9) = 'many');
  Assert(Guard(True) = -2);
end;

[Test]
procedure Generics;
begin
  Assert(First<Integer>([1, 2]) = 1);
  Assert(First<string>(['a']) = 'a');
  var B := TBox<Integer>.Create;
  B.Put(3);
end;

end.
