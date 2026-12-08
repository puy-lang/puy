// puy-test: random=1234567890123
program CryptoRandom;

// TCryptoRandom of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 2): the lengths of Bytes,
// Fill and Token, the alphabet of Token, that Range stays in its range, and the arguments that
// raise EArgumentOutOfRangeException. The runner's source repeats one value, so no values are
// written (tests/cli/crypto_random_seed checks that two calls differ with the OS source).
uses
  System.SysUtils, Puy.Crypto;

procedure Check(const What: string; P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

function InAlphabet(const S: string): Boolean;
begin
  Result := True;
  for var C in S do
    if not (C in ['A'..'Z', 'a'..'z', '0'..'9', '-', '_']) then
      Exit(False);
end;

procedure Ranges(MinValue, MaxValue: Int64);
begin
  var Inside := True;
  for var I := 1 to 100 do
  begin
    var V := TCryptoRandom.Range(MinValue, MaxValue);
    if (V < MinValue) or (V >= MaxValue) then
      Inside := False;
  end;
  WriteLn('Range(', MinValue, ', ', MaxValue, '): ', Inside);
end;

begin
  WriteLn('Bytes: ', Length(TCryptoRandom.Bytes(0)), ' ', Length(TCryptoRandom.Bytes(1)), ' ',
    Length(TCryptoRandom.Bytes(1000)));

  var Buffer: TBytes;
  SetLength(Buffer, 16);
  TCryptoRandom.Fill(Buffer);
  WriteLn('Fill: ', Length(Buffer));
  var EmptyBuffer: TBytes := nil;
  TCryptoRandom.Fill(EmptyBuffer);
  WriteLn('Fill empty: ', Length(EmptyBuffer));

  // The default is 32 bytes: 43 characters of URL-safe Base64 without `=`
  var T := TCryptoRandom.Token;
  WriteLn('Token: ', Length(T), ' ', InAlphabet(T));
  WriteLn('Token(1): ', Length(TCryptoRandom.Token(1)));
  WriteLn('Token(16): ', Length(TCryptoRandom.Token(16)), ' ', InAlphabet(TCryptoRandom.Token(16)));
  WriteLn('Token(100): ', Length(TCryptoRandom.Token(100)));

  Ranges(0, 1);
  Ranges(0, 10);
  Ranges(-5, 5);
  Ranges(High(Int64) - 1, High(Int64));
  Ranges(Low(Int64), High(Int64));
  Ranges(Low(Int64), Low(Int64) + 3);

  Check('Bytes(-1)',
    procedure
    begin
      TCryptoRandom.Bytes(-1);
    end);
  Check('Range(5, 5)',
    procedure
    begin
      TCryptoRandom.Range(5, 5);
    end);
  Check('Range(6, 5)',
    procedure
    begin
      TCryptoRandom.Range(6, 5);
    end);
  Check('Token(0)',
    procedure
    begin
      TCryptoRandom.Token(0);
    end);
  Check('Token(-1)',
    procedure
    begin
      TCryptoRandom.Token(-1);
    end);
end.
