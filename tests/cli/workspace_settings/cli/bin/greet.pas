// The member's `[warnings]` and `[runtime]` over the workspace's, key by key: the unused
// variable says nothing, the unreachable code is a warning rather than an error, and the random
// seed is the member's
uses
  Acme.Core, Puy.Runtime;

procedure Show;
var
  Unused: Integer;
begin
  WriteLn(Greeting);
  Exit;
  WriteLn('never');
end;

Show;
for var R in TRuntime.Snapshot.Settings do
  if (R.Name = 'random-seed') or (R.Name = 'shutdown-grace') then
    WriteLn(R.Name, ' = ', R.Value);
