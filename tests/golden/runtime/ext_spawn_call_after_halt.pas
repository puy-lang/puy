// puy-test: test-ext, clock=0
program ExtSpawnCallAfterHalt;

// Once a callback ran Halt, no Pascal runs before the extension's call returns
// (docs/spec/extensions.md 5.2): a task it starts after that does not start, its future failing
// with Halt (5.7).

uses
  TestExt;

begin
  CallThenSpawn(
    function(X: Integer): Integer
    begin
      WriteLn('callback ', X);
      if X = 1 then
        Halt(4);
      Result := X;
    end);
  WriteLn('not reached');
end.
