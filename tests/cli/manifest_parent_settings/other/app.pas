program App;

// After .. the program's own manifest must still supply the runtime settings.
uses
  Puy.Runtime;

begin
  for var R in TRuntime.Snapshot.Settings do
    if R.Name = 'random-seed' then
      WriteLn(R.Value);
end.
