unit Core_test;

// `puy test` at the root of a workspace runs the tests of each member in turn

interface

implementation

uses
  Acme.Core;

[Test]
procedure Greets;
begin
  Assert(Greeting = 'hello from core');
end;

end.
