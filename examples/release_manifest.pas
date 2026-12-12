program ReleaseManifest;

// Package release files into a Base64 manifest and check their SHA-256 digests
// after unpacking them.
uses
  System.Hash,
  System.NetEncoding,
  System.SysUtils,
  System.ZLib;

type
  TManifestEntry = record
    FileName: string;
    FileSize: Integer;
    CompressedSize: Integer;
    Digest: string;
    Payload: string;
  end;

function Sha256(const Data: TBytes): string;
begin
  var Hash := THashSHA2.Create(TSHA2Version.SHA256);
  Hash.Update(Data);
  Result := Hash.HashAsString;
end;

function PackFile(const FileName: string; const Data: TBytes): TManifestEntry;
begin
  var Compressed: TBytes;
  ZCompress(Data, Compressed);
  Result := Default(TManifestEntry);
  Result.FileName := FileName;
  Result.FileSize := Length(Data);
  Result.CompressedSize := Length(Compressed);
  Result.Digest := Sha256(Data);
  Result.Payload := TNetEncoding.Base64.EncodeBytesToString(Compressed);
end;

function UnpackFile(const Entry: TManifestEntry): TBytes;
begin
  var Compressed := TNetEncoding.Base64.DecodeStringToBytes(Entry.Payload);
  ZDecompress(Compressed, Result);
end;

function MatchesManifest(const Entry: TManifestEntry; const Data: TBytes): Boolean;
begin
  Result := (Length(Data) = Entry.FileSize) and (Sha256(Data) = Entry.Digest);
end;

begin
  var Readme := TEncoding.UTF8.GetBytes(
    'Puy Tools 1.0'#10'Install: unpack the files and run the setup command.'#10
  );
  var Settings := TEncoding.UTF8.GetBytes(
    '[server]'#10'host = localhost'#10'port = 8080'#10 +
        '[metrics]'#10'host = localhost'#10'port = 8081'#10
  );
  var Manifest: TArray<TManifestEntry> := [
    PackFile('README.txt', Readme),
    PackFile('settings.ini', Settings)
  ];

  WriteLn('Release manifest');
  for var Entry in Manifest do
  begin
    WriteLn(
      Entry.FileName,
      ' (',
      Entry.FileSize,
      ' bytes, ',
      Entry.CompressedSize,
      ' compressed bytes)'
    );
    WriteLn('  SHA-256: ', Entry.Digest);
    WriteLn('  Base64:  ', Entry.Payload);
  end;

  // Read the payloads back from the manifest and check against the trusted digests.
  for var Entry in Manifest do
  begin
    var Verified := MatchesManifest(Entry, UnpackFile(Entry));
    WriteLn(Entry.FileName, ' verified: ', Verified);
    Assert(Verified, 'A release file failed verification');
  end;

  var Entry := Manifest[0];
  var Changed := UnpackFile(Entry);
  Changed[0] := Changed[0] xor 1;
  // Recompress to produce valid zlib data with a different SHA-256 digest.
  var Tampered := PackFile(Entry.FileName, Changed);
  var Rejected := not MatchesManifest(Entry, UnpackFile(Tampered));
  WriteLn(Entry.FileName, ' with one byte changed rejected: ', Rejected);
  Assert(Rejected, 'A modified release file passed verification');
end.
