// puy-test: test-fs, clock=0
program TemplatesFiles;

// TTemplateFileLoader (docs/spec/stdlib/Puy.Templates/README.md 6.2): the files under a
// directory, names that would leave it, and another file system.

uses
  Puy.Templates, Puy.Testing, System.IOUtils, System.SysUtils;

begin
  TDirectory.CreateDirectory('site/mail');
  TFile.WriteAllText('site/base.html', 'B{% block a %}{% endblock %}', TEncoding.UTF8);
  TFile.WriteAllText('site/mail/x.html',
      '{% extends "../base.html" %}{% block a %}é{{ x }}{% endblock %}');
  TFile.WriteAllText('secret.html', 'secret');
  var E := TTemplateEngine.Create('site');
  WriteLn(E.Render('mail/x.html', ['x', 1]));
  WriteLn(TTemplateEngine.Create('').Render('site/mail/x.html', ['x', 2]));

  var L := TTemplateFileLoader.Create('site');
  var S := '';
  var Names: TArray<string> := ['base.html', 'none.html', 'mail', '', '.', '../secret.html', 'mail/../base.html',
      '/base.html', 'mail//x.html', 'mail\x.html', 'c:base.html', 'base.html'#0, 'none/x.html',
      'base.html/x', 'mail/x.html/y/z'];
  for var Name in Names do
    WriteLn('[', Name.Replace(#0, '#0'), '] ', L.TryLoad(Name, S), ' ', Length(S));

  // A file larger than one read
  TFile.WriteAllText('site/large.html', StringOfChar('é', 100000) + '{{ x }}');
  WriteLn(Length(E.Render('large.html', ['x', 'end'])));

  var FS := TMemoryFileSystem.Create;
  TFileSystem.Install(FS);
  try
    TDirectory.CreateDirectory('t');
    TFile.WriteAllText('t/a', 'memory');
    // The disk is what is installed when the template is read
    WriteLn(TTemplateEngine.Create('t').Render('a', []));
  finally
    TFileSystem.Uninstall;
  end;
  WriteLn(TTemplateEngine.Create([TTemplateFileLoader.Create(FS, 't')]).Render('a', []));
end.
