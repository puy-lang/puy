(*! puy
resources = ["data/*.txt", "nothing/*"]
*)
// A script names its files at the top of its inline metadata, from its directory
// (docs/spec/build.md 5.1).
uses Puy.Resources;
begin
  for var Name in TResources.List do
    WriteLn(Name, ': ', TResources.ReadAllText(Name));
end;
