unit greet_test;

// Uses the script next to it, which uses its dependency; the debug record shows its `[runtime]`

interface

implementation

uses greet, Puy.Logging;

[Test]
procedure Doubles;
begin
  Assert(Doubled(4) = 8);
  Log.Debug('debug is on');
end;

end.
