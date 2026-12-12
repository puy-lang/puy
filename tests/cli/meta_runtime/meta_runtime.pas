(*! puy
# `[runtime]` of inline metadata gives the runtime settings as in `puy.toml`
[runtime]
shutdown-grace = 300
*)
uses
  Puy.Runtime;

for var R in TRuntime.Snapshot.Settings do
  if R.Name = 'shutdown-grace' then
    WriteLn(R.Name, ' = ', R.Value, ' (', Ord(R.Source), ')');
