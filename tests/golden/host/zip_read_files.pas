// puy-test: test-fs
program ZipReadFiles;

// Archives opened by file name on the runner's file system in memory: Open reads the file
// (EFOpenError when it is missing) and IsValid answers without raising.
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Zip;

const
  NoteZip: array[0..131] of Byte = (
    $50, $4B, $03, $04, $14, $00, $00, $00, $08, $00, $8F, $52, $CF, $52, $23, $99, $AE, $81,
    $12, $00, $00, $00, $10, $00, $00, $00, $08, $00, $00, $00, $6E, $6F, $74, $65, $2E, $74,
    $78, $74, $4B, $54, $C8, $CB, $2F, $49, $55, $C8, $CC, $53, $48, $54, $48, $CB, $CC, $49,
    $05, $00, $50, $4B, $01, $02, $14, $03, $14, $00, $00, $00, $08, $00, $8F, $52, $CF, $52,
    $23, $99, $AE, $81, $12, $00, $00, $00, $10, $00, $00, $00, $08, $00, $00, $00, $00, $00,
    $00, $00, $00, $00, $00, $00, $80, $01, $00, $00, $00, $00, $6E, $6F, $74, $65, $2E, $74,
    $78, $74, $50, $4B, $05, $06, $00, $00, $00, $00, $01, $00, $01, $00, $36, $00, $00, $00,
    $38, $00, $00, $00, $00, $00
  );

begin
  var Data: TBytes;
  SetLength(Data, Length(NoteZip));
  for var I := 0 to High(NoteZip) do
    Data[I] := NoteZip[I];
  TFile.WriteAllBytes('note.zip', Data);
  TFile.WriteAllBytes('broken.zip', Copy(Data, 0, 100));

  var Zip := TZipFile.Create;
  Zip.Open('note.zip', TZipMode.zmRead);
  var Bytes: TBytes;
  Zip.Read('note.txt', Bytes);
  WriteLn(Zip.FileCount, ' ', Zip.FileNames[0], ': ', TEncoding.UTF8.GetString(Bytes));
  // Opening again closes the file first
  Zip.Open('/work/note.zip', TZipMode.zmRead);
  WriteLn('again: ', Zip.FileCount);
  Zip.Close;

  try
    Zip.Open('missing.zip', TZipMode.zmRead);
  except
    on E: EFOpenError do
      WriteLn('missing: ', E.ClassName, ' (mode ', Ord(Zip.Mode), ')');
  end;
  try
    Zip.Open('broken.zip', TZipMode.zmRead);
  except
    on E: EZipException do
      WriteLn('broken: ', E.Message, ' (mode ', Ord(Zip.Mode), ')');
  end;
  Zip.Free;

  WriteLn('IsValid: ', TZipFile.IsValid('note.zip'), ' ', TZipFile.IsValid('broken.zip'), ' ',
    TZipFile.IsValid('missing.zip'), ' ', TZipFile.IsValid('/work'));
end.
