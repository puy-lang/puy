program HashNonCryptographic;

// Bob Jenkins' lookup3 (hashlittle) and FNV-1a (32 bit) against their published reference
// values, the initial value of lookup3, and the incremental forms.
uses
  System.SysUtils, System.Hash;

begin
  // lookup3: the reference values published with the algorithm
  WriteLn('lookup3 "" 0: ', IntToHex(THashBobJenkins.GetHashValue(nil, 0, 0), 8));
  WriteLn('lookup3 "" deadbeef: ', IntToHex(THashBobJenkins.GetHashValue(nil, 0, -559038737 { $DEADBEEF }), 8));
  var Four := TEncoding.UTF8.GetBytes('Four score and seven years ago');
  WriteLn('lookup3 0: ', IntToHex(THashBobJenkins.GetHashValue(Four, Length(Four), 0), 8));
  WriteLn('lookup3 1: ', IntToHex(THashBobJenkins.GetHashValue(Four, Length(Four), 1), 8));
  WriteLn('lookup3 string: ', IntToHex(THashBobJenkins.GetHashValue('Four score and seven years ago'), 8));
  WriteLn('lookup3 as string: ', THashBobJenkins.GetHashString('Four score and seven years ago'));

  // The record starts from 0; each update hashes with the hash so far as the initial value
  var J := THashBobJenkins.Create;
  WriteLn('lookup3 nothing: ', J.HashAsInteger);
  J.Update(Four);
  WriteLn('lookup3 one update: ', J.HashAsString);
  J.Update(Four, 4);
  var Chained := THashBobJenkins.GetHashValue(Four, 4, THashBobJenkins.GetHashValue(Four, Length(Four), 0));
  WriteLn('lookup3 chained: ', J.HashAsInteger = Chained);
  J.Reset(1);
  J.Update('Four score and seven years ago');
  WriteLn('lookup3 Reset(1): ', J.HashAsString);
  var Bytes := J.HashAsBytes;
  WriteLn('lookup3 bytes: ', Bytes[0], ' ', Bytes[1], ' ', Bytes[2], ' ', Bytes[3]);
  var Zero := Default(THashBobJenkins);
  Zero.Update(Four);
  WriteLn('lookup3 default record: ', Zero.HashAsString);

  // Every length of the last block, 0 to 12 bytes past a full block
  var Long := TEncoding.UTF8.GetBytes('abcdefghijklmnopqrstuvwxy');
  for var N := 12 to 25 do
    Write(IntToHex(THashBobJenkins.GetHashValue(Long, N), 8).ToLower, ' ');
  WriteLn;

  // FNV-1a: the reference values of the specification
  WriteLn('FNV-1a "": ', THashFNV1a32.GetHashString(''));
  WriteLn('FNV-1a a: ', THashFNV1a32.GetHashString('a'));
  WriteLn('FNV-1a foobar: ', THashFNV1a32.GetHashString('foobar'));
  WriteLn('FNV-1a value: ', IntToHex(THashFNV1a32.GetHashValue('foobar'), 8));
  var Foobar := TEncoding.UTF8.GetBytes('foobar');
  WriteLn('FNV-1a bytes: ', IntToHex(THashFNV1a32.GetHashValue(Foobar, 3), 8));

  // The record starts from the offset basis, also as a default value, and goes on byte by byte
  var F := Default(THashFNV1a32);
  WriteLn('FNV-1a nothing: ', F.HashAsString);
  F.Update('foo');
  F.Update(Foobar, 0);
  F.Update('bar');
  WriteLn('FNV-1a in pieces: ', F.HashAsString);
  var G := F;
  G.Update('!');
  WriteLn('FNV-1a copy: ', F.HashAsString, ' ', G.HashAsInteger = THashFNV1a32.GetHashValue('foobar!'));
  F.Reset(0);
  F.Update('a');
  WriteLn('FNV-1a Reset(0): ', F.HashAsString);
  F.Reset;
  WriteLn('FNV-1a Reset: ', F.HashAsString);

  try
    F.Update(Foobar, 7);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
