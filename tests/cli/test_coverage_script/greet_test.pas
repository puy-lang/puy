unit greet_test;

interface

implementation

uses
  greet;

[Test]
procedure Greets;
begin
  Assert(Greeting('x') = 'hello x');
end;

end.
