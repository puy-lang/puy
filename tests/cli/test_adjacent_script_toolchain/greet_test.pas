unit greet_test;

interface

implementation

uses greet;

[Test]
procedure Greets;
begin
  Assert(Greet = 'hi');
end;

end.
