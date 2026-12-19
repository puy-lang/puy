(*! puy
resources = ["data/*"]
resources-gzip = ["**/*.txt"]
*)
// `puy run` reads the files from the disk as they are, whatever `resources-gzip` names
// (docs/spec/build.md 5.5).
uses System.SysUtils, Puy.Resources;
begin
  WriteLn(TResources.ReadAllText('data/a.txt'));
  for var E in TResources.Catalog do
    WriteLn(E.Name, ' ', E.Size, ' ', Ord(E.Encoding), ' ', E.StoredSize, ' [', E.Digest, ']');
  var FS := TResourceFileSystem(TResources.FileSystem as TObject);
  WriteLn(Ord(FS.Entry('/data/a.txt').Encoding), ' ', Length(FS.OpenStored('data/a.txt').Read(100)));
  try
    FS.Entry('data');
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;
