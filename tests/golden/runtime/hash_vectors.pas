program HashVectors;

// The published test vectors: the test suite of RFC 1321 for MD5 and the examples of FIPS 180
// for SHA-1 and SHA-2, one-shot and fed in pieces, with the block and hash sizes.
uses
  System.SysUtils, System.Hash;

const
  Abc = 'abc';
  Two = 'abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq';
  Four = 'abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmn' +
    'hijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu';

procedure Md5(const S: string);
begin
  WriteLn('MD5 ("', S, '") = ', THashMD5.GetHashString(S));
end;

// A million 'a', fed in pieces of 1000 bytes
function MillionA(Version: TSHA2Version): string;
begin
  var Piece: TBytes;
  SetLength(Piece, 1000);
  for var I := 0 to High(Piece) do
    Piece[I] := Ord('a');
  var H := THashSHA2.Create(Version);
  for var I := 1 to 1000 do
    H.Update(Piece);
  Result := H.HashAsString;
end;

function MillionASha1: string;
begin
  var Piece: TBytes;
  SetLength(Piece, 1000);
  for var I := 0 to High(Piece) do
    Piece[I] := Ord('a');
  var H := THashSHA1.Create;
  for var I := 1 to 1000 do
    H.Update(Piece);
  Result := H.HashAsString;
end;

begin
  // RFC 1321, A.5
  Md5('');
  Md5('a');
  Md5('abc');
  Md5('message digest');
  Md5('abcdefghijklmnopqrstuvwxyz');
  Md5('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789');
  Md5('12345678901234567890123456789012345678901234567890123456789012345678901234567890');

  // FIPS 180 examples
  WriteLn('SHA-1 abc: ', THashSHA1.GetHashString(Abc));
  WriteLn('SHA-1 two blocks: ', THashSHA1.GetHashString(Two));
  WriteLn('SHA-1 million a: ', MillionASha1);
  WriteLn('SHA-256 abc: ', THashSHA2.GetHashString(Abc));
  WriteLn('SHA-256 two blocks: ', THashSHA2.GetHashString(Two));
  WriteLn('SHA-256 million a: ', MillionA(TSHA2Version.SHA256));
  WriteLn('SHA-384 abc: ', THashSHA2.GetHashString(Abc, TSHA2Version.SHA384));
  WriteLn('SHA-384 two blocks: ', THashSHA2.GetHashString(Four, TSHA2Version.SHA384));
  WriteLn('SHA-512 abc: ', THashSHA2.GetHashString(Abc, TSHA2Version.SHA512));
  WriteLn('SHA-512 two blocks: ', THashSHA2.GetHashString(Four, TSHA2Version.SHA512));
  WriteLn('SHA-512/256 abc: ', THashSHA2.GetHashString(Abc, TSHA2Version.SHA512_256));
  WriteLn('SHA-512/256 two blocks: ',
    THashSHA2.GetHashString(Four, TSHA2Version.SHA512_256));

  // Pieces give the same hash as one go, and the bytes are those of the string
  var H := THashMD5.Create;
  H.Update('message ');
  H.Update(TEncoding.UTF8.GetBytes('digest!'), 6);
  WriteLn('MD5 in pieces: ', H.HashAsString);
  var Bytes := THashSHA2.GetHashBytes(Abc, TSHA2Version.SHA512_256);
  WriteLn('SHA-512/256 bytes: ', Length(Bytes), ' first ', Bytes[0], ' last ', Bytes[High(Bytes)]);

  // A string is hashed as UTF-8
  WriteLn('SHA-256 UTF-8: ', THashSHA2.GetHashString('日本語'));

  // Sizes
  WriteLn('MD5: block ', THashMD5.Create.GetBlockSize, ' hash ', THashMD5.Create.GetHashSize);
  WriteLn('SHA-1: block ', THashSHA1.Create.GetBlockSize, ' hash ', THashSHA1.Create.GetHashSize);
  for var V := Low(TSHA2Version) to High(TSHA2Version) do
  begin
    var S := THashSHA2.Create(V);
    WriteLn(V.ToString, ': block ', S.GetBlockSize, ' hash ', S.GetHashSize);
  end;
end.
