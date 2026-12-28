program HashCrc32;

// THashCRC32 against published CRC-32 values, ranges of a byte array, data given in pieces, the
// forms of the result, and the arguments out of range.
uses
  System.SysUtils, System.Hash;

procedure Refused(const Name: string; const Call: TProc);
begin
  try
    Call();
    WriteLn(Name, ': accepted');
  except
    on E: EArgumentOutOfRangeException do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  // The check value of CRC-32 is above High(Integer): GetHashValue gives it as it is written
  WriteLn('check value: ', THashCRC32.GetHashValue('123456789') = $CBF43926);
  WriteLn('empty: ', THashCRC32.GetHashString(''));
  WriteLn('a: ', THashCRC32.GetHashString('a'));
  WriteLn('fox: ', THashCRC32.GetHashString('The quick brown fox jumps over the lazy dog'));
  // Strings are hashed as UTF-8
  WriteLn('UTF-8: ', THashCRC32.GetHashString('日本語'));

  // Ranges of a byte array
  var Data := TEncoding.UTF8.GetBytes('xx123456789yyy');
  WriteLn('range: ', IntToHex(THashCRC32.GetHashValue(Data, 2, 9), 8));
  WriteLn('whole: ', THashCRC32.GetHashValue(Data) = THashCRC32.GetHashValue('xx123456789yyy'));
  WriteLn('head: ', THashCRC32.GetHashValue(Data, 5) = THashCRC32.GetHashValue('xx123'));
  WriteLn('empty at the end: ', THashCRC32.GetHashValue(Data, Length(Data), 0));
  WriteLn('nil: ', THashCRC32.GetHashValue(nil, 0, 0));

  // The same value wherever the data is split
  var Same := 0;
  for var Split := 0 to 9 do
  begin
    var P := THashCRC32.Create;
    P.Update(Data, 2, Split);
    P.Update(Data, 2 + Split, 9 - Split);
    if P.HashAsCardinal = $CBF43926 then
      Inc(Same);
  end;
  WriteLn('split: ', Same, ' of 10');

  // The forms of the result, and going on after reading it, also in a copy
  var H := Default(THashCRC32);
  WriteLn('nothing: ', H.HashAsString);
  H.Update('1234');
  WriteLn('so far: ', H.HashAsString, ' ', H.HashAsBytes[0]);
  H.Update(TEncoding.UTF8.GetBytes('56'));
  var Copied := H;
  H.Update(TEncoding.UTF8.GetBytes('789yyy'), 3);
  WriteLn('string: ', H.HashAsString);
  WriteLn('cardinal: ', H.HashAsCardinal);
  WriteLn('integer: ', H.HashAsInteger);
  var Bytes := H.HashAsBytes;
  WriteLn('bytes: ', Bytes[0], ' ', Bytes[1], ' ', Bytes[2], ' ', Bytes[3]);
  WriteLn('GetHashBytes: ', Length(THashCRC32.GetHashBytes('a')), ' ', THashCRC32.GetHashBytes('a')[0]);
  WriteLn('copy: ', Copied.HashAsCardinal = THashCRC32.GetHashValue('123456'));

  // Reset starts again, or goes on from a value computed before
  H.Reset;
  WriteLn('Reset: ', H.HashAsCardinal);
  H.Reset(THashCRC32.GetHashValue('12345'));
  H.Update('6789');
  WriteLn('Reset(value): ', H.HashAsString);

  Refused('length', procedure begin THashCRC32.GetHashValue(Data, 15); end);
  Refused('negative length', procedure begin THashCRC32.GetHashValue(Data, 0, -1); end);
  Refused('offset', procedure begin THashCRC32.GetHashValue(Data, 15, 0); end);
  Refused('negative offset', procedure begin THashCRC32.GetHashValue(Data, -1, 1); end);
  Refused('range past the end', procedure begin THashCRC32.GetHashValue(Data, 10, 5); end);
  Refused('large range', procedure begin THashCRC32.GetHashValue(Data, 1, High(Integer)); end);
  Refused('Update length', procedure
    begin
      var U := THashCRC32.Create;
      U.Update(Data, 15);
    end);
  Refused('Update range', procedure
    begin
      var U := THashCRC32.Create;
      U.Update(Data, 10, 5);
    end);
  Refused('Update offset', procedure
    begin
      var U := THashCRC32.Create;
      U.Update(Data, -1, 5);
    end);
end.
