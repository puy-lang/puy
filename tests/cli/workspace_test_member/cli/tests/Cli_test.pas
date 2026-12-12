unit Cli_test;

// A member's tests see the units of the members it depends on

interface

implementation

uses
  Acme.Core;

[Test]
procedure SeesCore;
begin
  Assert(Greeting <> '');
end;

end.
