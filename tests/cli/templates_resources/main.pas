// The templates among the files embedded in the program (`resources` of puy.toml;
// docs/spec/stdlib/Puy.Templates/README.md 6.2), after a loader that changes one of them.
program Main;

uses Puy.Resources, Puy.Templates;

begin
  var Files := TTemplateFileLoader.Create(TResources.FileSystem, 'templates');
  Write(TTemplateEngine.Create([Files]).Render('page.html', ['name', '<Ann>']));
  var Changed := TTemplateMemoryLoader.Create.Add('parts/name.html', '* {{ name }} *');
  Write(TTemplateEngine.Create([Changed, Files]).Render('page.html', ['name', 'Ann']));
  try
    TTemplateEngine.Create([Files]).Render('../puy.toml', []);
  except
    on E: ETemplateNotFound do
      WriteLn(E.Message);
  end;
end.
