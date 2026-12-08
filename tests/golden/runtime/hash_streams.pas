// puy-test: test-fs, clock=100
program HashStreams;

// Streams are hashed from their position to their end in chunks, files through the installed
// file system; a missing file raises the error of opening it.
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Hash, Puy.Testing;

begin
  TFileSystem.Install(TMemoryFileSystem.Create);
  // Larger than one chunk of 64 KiB
  var Data: TBytes;
  SetLength(Data, 200000);
  for var I := 0 to High(Data) do
    Data[I] := Byte(I mod 251);
  TFile.WriteAllBytes('data.bin', Data);

  var Whole := THashSHA2.Create;
  Whole.Update(Data);
  WriteLn('stream = bytes: ', THashSHA2.GetHashString(TBytesStream.Create(Data)) = Whole.HashAsString);
  WriteLn('file = bytes: ', THashSHA2.GetHashStringFromFile('data.bin') = Whole.HashAsString);
  WriteLn('SHA-1 file: ', THashSHA1.GetHashStringFromFile('data.bin'));
  WriteLn('MD5 file: ', THashMD5.GetHashStringFromFile('data.bin'));
  WriteLn('SHA-384 file bytes: ', Length(THashSHA2.GetHashBytesFromFile('data.bin', TSHA2Version.SHA384)));

  // From the position of the stream
  var Stream := TBytesStream.Create(TEncoding.UTF8.GetBytes('xxabc'));
  Stream.Position := 2;
  WriteLn('from position: ', THashMD5.GetHashString(Stream));
  WriteLn('at the end: ', THashMD5.GetHashString(Stream));
  Stream.Position := 2;
  WriteLn('bytes: ', Length(THashSHA1.GetHashBytes(Stream)));

  try
    THashMD5.GetHashStringFromFile('missing.bin');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
end.
