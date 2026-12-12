program App;

uses
  System.SysUtils, Puy.Resources, Acme.Tz, Acme.Ui;

procedure Show(const Name: string);
begin
  try
    WriteLn(Name, ': ', TResources.ReadAllText(Name).TrimRight);
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  // Each library reads its own files by the names from its root
  Write(Render);
  Write(Zones);
  WriteLn(Notes);
  // Full names read the files of any package; `overrides/` replaces them there too
  Show('static/app.txt');
  Show('@acme/app/static/app.txt');
  Show('@acme/ui/templates/page.html');
  Show('@acme/ui/templates/footer.html');
  Show('@acme/tz/data/zones.txt');
  Show('@acme/tz/data/aliases.txt');
  // In the archive, but not one of the files its `resources` names
  Show('@acme/tz/extra/notes.txt');
  Show('@acme/tz/puy.toml');
  // A replacement is not a file of the package by itself
  Show('@acme/ui/templates/missing.html');
  Show('@acme/other/a.txt');
  for var Name in TResources.List('@acme/ui') do
    WriteLn('ui: ', Name);
  for var Name in TResources.List('@acme/tz/data') do
    WriteLn('tz: ', Name);
  WriteLn(TResources.Exists('@acme/tz/data'), ' ', TResources.Exists('@acme/tz/data/zones.txt'));
end.
