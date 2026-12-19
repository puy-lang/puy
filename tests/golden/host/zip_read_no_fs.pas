// puy-test: no-fs
program ZipReadNoFs;

// Without a file system the entries by file name fail as TFileStream does
// (ENotSupportedException), IsValid answers False, and archives in streams still read and
// write.
uses
  System.SysUtils, System.Classes, System.Zip;

begin
  WriteLn('IsValid: ', TZipFile.IsValid('note.zip'));
  var Zip := TZipFile.Create;
  try
    Zip.Open('note.zip', TZipMode.zmRead);
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ' (mode ', Ord(Zip.Mode), ')');
  end;
  // An empty archive: only the end of central directory record
  var Empty: TBytes := [$50, $4B, $05, $06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  Zip.Open(TBytesStream.Create(Empty), TZipMode.zmRead);
  WriteLn('in memory: ', Zip.FileCount);
  try
    Zip.Open('new.zip', TZipMode.zmWrite);
  except
    on E: ENotSupportedException do
      WriteLn('write: ', E.ClassName, ' (mode ', Ord(Zip.Mode), ')');
  end;
  Zip.Open(TBytesStream.Create, TZipMode.zmWrite);
  try
    Zip.Add('note.txt');
  except
    on E: ENotSupportedException do
      WriteLn('Add: ', E.ClassName, ', entries: ', Zip.FileCount);
  end;
  Zip.Free;
end.
