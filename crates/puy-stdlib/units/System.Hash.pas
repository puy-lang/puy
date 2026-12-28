unit System.Hash;

// Hashes of data (docs/spec/stdlib/System.Hash/README.md): the cryptographic hashes MD5, SHA-1
// and SHA-2, computed in Rust (System.Hash.Native), and the non-cryptographic hashes Bob
// Jenkins' lookup3 and FNV-1a (32 bit), written here from the published descriptions of the
// algorithms. CRC-32 is computed by the function System.ZLib uses (System.ZLib.Native). Strings
// are hashed as UTF-8 and hashes are written as lowercase hexadecimal.

interface

uses
  System.Classes,
  System.Hash.Native,
  System.SysUtils;

type
  EHashException = class(Exception);

  // SHA-224 and SHA-512/224 are not provided (System.Hash.unavailable)
  TSHA2Version = (SHA256, SHA384, SHA512, SHA512_256);

{$I System.Hash/Digests.Interface.inc}

{$I System.Hash/NonCryptographic.Interface.inc}

implementation

uses
  System.ZLib.Native;

const
  // The algorithm numbers of System.Hash.Native: SHA-2 is AlgorithmSHA256 + Ord(TSHA2Version)
  AlgorithmMD5 = 0;
  AlgorithmSHA1 = 1;
  AlgorithmSHA256 = 2;
  // The size of the chunks a stream is read in
  StreamChunkSize = 65536;

function Sha2Algorithm(Version: TSHA2Version): Byte;
begin
  Result := AlgorithmSHA256 + Ord(Version);
end;

function HexOf(const Bytes: TBytes): string;
const
  Digits = '0123456789abcdef';
begin
  SetLength(Result, 2 * Length(Bytes));
  for var I := 0 to High(Bytes) do
  begin
    Result[2 * I + 1] := Digits[Bytes[I] shr 4 + 1];
    Result[2 * I + 2] := Digits[Bytes[I] and 15 + 1];
  end;
end;

procedure CheckLength(const AData: TBytes; ALength: Integer);
begin
  if (ALength < 0) or (ALength > Length(AData)) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'length %d is out of range 0..%d',
      [ALength, Length(AData)]
    );
end;

procedure CheckRange(const AData: TBytes; AOffset, ALength: Integer);
begin
  if (AOffset < 0) or (AOffset > Length(AData)) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'offset %d is out of range 0..%d',
      [AOffset, Length(AData)]
    );
  if (ALength < 0) or (ALength > Length(AData) - AOffset) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'length %d is out of range 0..%d',
      [ALength, Length(AData) - AOffset]
    );
end;

// Hashes data into the state a record holds. The state is created by the first update, and
// copied first when another record shares it (an assignment copies the record and shares the
// state; docs/design/crypto.md 4.3). Taking the state out of the field before asking leaves the
// local variable as its only reference unless another record holds it; the write to the field
// also makes the record itself unique when an assignment shared it.
procedure DigestUpdate(
  var State: TDigestState;
  var Finished: Boolean;
  Algorithm: Byte;
  const AData: TBytes;
  ALength: Integer
);
begin
  if Finished then
    raise EHashException.Create('the hash was finished: call Reset before Update');
  CheckLength(AData, ALength);
  var S := State;
  State := nil;
  if S = nil then
    S := TDigestState.Create(Algorithm)
  else if not S.IsUnique then
    S := S.CloneState;
  try
    S.Update(AData, ALength);
  finally
    State := S;
  end;
end;

function DigestFinish(const State: TDigestState; var Finished: Boolean; Algorithm: Byte): TBytes;
begin
  Finished := True;
  if State = nil then
    Result := HashBytes(Algorithm, nil)
  else
    Result := State.Finish;
end;

function DigestStream(Algorithm: Byte; const AStream: TStream): TBytes;
begin
  var State := TDigestState.Create(Algorithm);
  var Buffer: TBytes;
  SetLength(Buffer, StreamChunkSize);
  repeat
    var N := AStream.Read(Buffer, Length(Buffer));
    if N <= 0 then
      Break;
    State.Update(Buffer, N);
  until False;
  Result := State.Finish;
end;

function DigestFile(Algorithm: Byte; const AFileName: string): TBytes;
begin
  Result := DigestStream(Algorithm, TFileStream.Create(AFileName, fmOpenRead));
end;

{$I System.Hash/Digests.Implementation.inc}

{$I System.Hash/NonCryptographic.Implementation.inc}

end.
