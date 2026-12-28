unit Acme.Duration_test;

interface

implementation

uses
  Acme.Duration;

[Test]
procedure OneMinute;
begin
  Assert(Minutes(1) = 60000);
end;

end.
