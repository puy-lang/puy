// A program of `bin/` reads the files of `[package]`, of `[executable]` and of its own
// `[executable.<name>]`, not another program's (docs/spec/build.md 5.1).
program B;
uses System.SysUtils, Puy.Resources;
begin
  for var Name in TResources.List do
    WriteLn(Name);
  try
    TResources.ReadAllText('a/a.txt');
  except
    on E: Exception do
      WriteLn(E.Message);
  end;
end.
