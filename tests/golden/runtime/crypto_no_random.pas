// puy-test: no-random
program CryptoNoRandom;

// Without a source of random numbers, TCryptoRandom raises ENotSupportedException, while what
// needs no random numbers still works (docs/spec/stdlib/Puy.Crypto/README.md 2, 6).
uses
  System.SysUtils, Puy.Crypto;

procedure Check(const What: string; P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Check('Bytes',
    procedure
    begin
      TCryptoRandom.Bytes(16);
    end);
  Check('UInt64',
    procedure
    begin
      TCryptoRandom.UInt64;
    end);
  Check('Range',
    procedure
    begin
      TCryptoRandom.Range(0, 10);
    end);
  Check('Token',
    procedure
    begin
      TCryptoRandom.Token;
    end);
  var Buffer: TBytes;
  SetLength(Buffer, 4);
  Check('Fill',
    procedure
    begin
      TCryptoRandom.Fill(Buffer);
    end);
  WriteLn('HMAC: ', Length(THmac.Compute(THashAlgorithm.haSHA256, Buffer, Buffer)));
  WriteLn('SecureEquals: ', TCrypto.SecureEquals('a', 'a'));
end.
