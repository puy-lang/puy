// puy-test: test-fs, clock=1781000000000000000, tz-offset=32400
program ZipWriteFiles;

// Add by file name on the runner's file system in memory (spec/stdlib/System.Zip/README.md 4, 6):
// the entry's time is the file's last write time in the local time in DOS form (2 seconds;
// before 1980 and after 2107 at the nearer end), its default name the file's name without the
// directory; Open by name creates the file (zmWrite) or adds to it (zmReadWrite).
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Zip;

procedure AddAt(Zip: TZipFile; const Name: string; const T: TDateTime);
begin
  TFile.WriteAllText(Name, Name);
  TFile.SetLastWriteTime(Name, T);
  Zip.Add(Name);
end;

begin
  TDirectory.CreateDirectory('sub');
  var Zip := TZipFile.Create;
  Zip.Open('times.zip', TZipMode.zmWrite);
  AddAt(Zip, 'sub/odd.txt', EncodeDate(2021, 6, 15) + EncodeTime(10, 20, 35, 999));
  AddAt(Zip, 'old.txt', EncodeDate(1975, 3, 1));
  AddAt(Zip, 'late.txt', EncodeDate(2150, 1, 1));
  AddAt(Zip, 'first.txt', EncodeDate(1980, 1, 1));
  for var I := 0 to Zip.FileCount - 1 do
    WriteLn(Zip.FileNames[I], ' ', IntToHex(Zip.FileInfo[I].ModifiedDateTime, 8));
  Zip.Close;

  Zip.Open('times.zip', TZipMode.zmReadWrite);
  Zip.Add(TEncoding.UTF8.GetBytes('now'), 'now.txt');
  Zip.Close;
  Zip.Open('times.zip', TZipMode.zmRead);
  var Bytes: TBytes;
  Zip.Read('odd.txt', Bytes);
  WriteLn(Zip.FileCount, ' entries, now.txt ', IntToHex(Zip.FileInfo[4].ModifiedDateTime, 8),
    ', odd.txt: ', TEncoding.UTF8.GetString(Bytes), ', file size ', TFile.ReadAllBytes(
    'times.zip').Length);
  Zip.Free;
end.
