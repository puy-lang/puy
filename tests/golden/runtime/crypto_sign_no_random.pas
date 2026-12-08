// puy-test: no-random
program CryptoSignNoRandom;

// Without a source of random numbers (docs/spec/stdlib/Puy.Crypto/README.md 11.5): Ed25519 and
// RSA PKCS#1 v1.5 still sign, and every algorithm still verifies, while generating keys, reading
// ECDSA private keys and signing with PSS raise ENotSupportedException.
uses
  System.SysUtils, Puy.Crypto;

const
  EdPem =
    '''
    -----BEGIN PRIVATE KEY-----
    MC4CAQAwBQYDK2VwBCIEIMbcik3cOZe8ThpU5S8ZfZmyQoOiIzpBNB+colfZIMmy
    -----END PRIVATE KEY-----
    ''';
  P256Pem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQghq5/Zwl410oQZOIV
    N2urHcG2fLqn4SZwjqp3LMCGG7ehRANCAASeag15YvCa98ZX3HyqOBeTx5lU9BeD
    uEhG4ETI8MSMAGabLsen7Djgkyo4PKep6YsXM68GCIEZ21c8akMRSmYo
    -----END PRIVATE KEY-----
    ''';
  P256Pub =
    '''
    -----BEGIN PUBLIC KEY-----
    MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEnmoNeWLwmvfGV9x8qjgXk8eZVPQX
    g7hIRuBEyPDEjABmmy7Hp+w44JMqODynqemLFzOvBgiBGdtXPGpDEUpmKA==
    -----END PUBLIC KEY-----
    ''';
  P256Sig =
    '''
    9ca97968ffb802fca33d952ab18bb61bfa88e4f4b33c414b063ef209969da2ca
    bd3e09f3ae9805f83c7beb45fa70a7a8bded4d0251bde88512cde4ad3381ac7c
    ''';
  RsaPem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQCmyHw3nn/A8c/G
    j24JZdKPrIydP+lMclh0Om53VziYBiie8At+GxaodBYBQ6t7nN5946tm3CXHaPrU
    Josq9rwhzBgEc7Ud+IhGDRzdm4S/LGhCx+LF8EpqAh9PpOhjLpraVfw8WXTxQ4Em
    Au13SxC6vhapIp1s5QS/OB6zCRXtr6e7gdrCFWKG66YIgRx6Nyhs4xLC7V+QcURd
    8AoJf1+/+jtn+rHH4KQXPPMTOuoj+eVdlG2x+Dgyw/4+Y0vSQCsKUS2EwW7359Q4
    DnOhvwQr8HC5cHG5OvG8dQiudVQ4To8QY3XFLpWW91h2KpteOrFYUqzK3G2dgvoi
    RzhF/xojAgMBAAECggEAA5IJLrui6oOCujJ53ZOjdVXxULB8kxljkWFq2f0xBfgj
    yHtFE7cKviJ2EiLbufK6xKEqGzKdUG6L6BzHH+1WS7bt0LKVbwXSDQXc11Wr+te9
    h6h1z1z8itZuyyqxmuX1hLUQiE419bBHRIQNh19BBW5qV8aY7irc9icCaTzJjmQK
    bXV6SDeV4w06aF7DgWmvnv+Bjrw0fK3JQg/gXdOhRzd4jYzdqmanNDp1wsLOX1KS
    1FLPICDv0bqDGTqcQDX+465mh+y89wyJuYTUJeljQNbKxmMCgZrit7HjbZTa8zOn
    7T20SUSbpkkcrYlXv+C0AkYNbxI5h16T+EQsZRkXiQKBgQDXOXCevgGohocw5bFn
    a3u8cYudbu6OU6ON6MsT31oNGgE+8CS5PyBHJVviMIWh/7yvp7vvHY/be2vgU0n+
    gSwcIK0vzFmZg8pjv+7ttY5OF6SG6IwECqw5Mzl7DzqwiJMGSvxEiJc3oYuGrazd
    6QazQIfouXJGkdhze2Dxx0acBwKBgQDGYZsLK7JFShZ18GtfoZUZBHEVq/zFCJGC
    qjetajEp/IHgurl3e1+LrYQCnOcSG6xN0I08idAx5dAHVv1MEnKOsqpWtFedSvfk
    geAV748y2EHEA0rPvIkwIMBduumHB2NhMdr2TiCYu3DAsgtIF4Pu89XEaQ+KMuB5
    XD6mmuoCBQKBgQDV5qKFQjYHtdw6vq34KRzLBtZJW20ASyPr8AeU8pBfIQ9H7Aez
    jIeZ7glJ3guSG8b9lOj1Fx5YdmuagWyy4tJiCh/Vt3T9W7wUMzdVTPHnrxu3cPtn
    MOxF1SE1qscbmED3KiNaQZ54jbdL3ORHkEc2c9Yfd9+ZP24uJ9sLsI/+lQKBgBgh
    n16IfjL3hCvshuMnIJ/ebnMYbLL7C9g9JHCvzjMxSAsyK4VhOIohHUHEHEeTni4J
    BGUszmqDbf62kjFCvTSmfxn07gNwLx9YvQ1uCplAvR8+10bVxEpacYv1RJrsRyZ3
    jg8QCd8KTfjir4Shd6cFeideMEm7Tpr0oZpalcSRAoGBAMiQYDIAY/cA5NiX0KCM
    X7nkWJ6P7rZ1cPJw4lchVgHxY+cafpTj7GmcplaP511liR+sGhWubD17l8R70wKz
    +8aE8/cX8ELwqwo7rb//rQFUwEJiLFVzCQTvwS8Y4Wys/3hDGWtteFBX/YFgNwdn
    hdeOnWGq4mc4fCb191CK8RU7
    -----END PRIVATE KEY-----
    ''';
  RsaPub =
    '''
    -----BEGIN PUBLIC KEY-----
    MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEApsh8N55/wPHPxo9uCWXS
    j6yMnT/pTHJYdDpud1c4mAYonvALfhsWqHQWAUOre5zefeOrZtwlx2j61CaLKva8
    IcwYBHO1HfiIRg0c3ZuEvyxoQsfixfBKagIfT6ToYy6a2lX8PFl08UOBJgLtd0sQ
    ur4WqSKdbOUEvzgeswkV7a+nu4HawhVihuumCIEcejcobOMSwu1fkHFEXfAKCX9f
    v/o7Z/qxx+CkFzzzEzrqI/nlXZRtsfg4MsP+PmNL0kArClEthMFu9+fUOA5zob8E
    K/BwuXBxuTrxvHUIrnVUOE6PEGN1xS6VlvdYdiqbXjqxWFKsytxtnYL6Ikc4Rf8a
    IwIDAQAB
    -----END PUBLIC KEY-----
    ''';
  RsaPssSig =
    '''
    38d952959c8fdbb53dc47cc0475c47e9fc7249b7cf80e32298504aa64ae0a5ed
    aeba1399007aa87e5efba7bae24a4ed99fee8ec8a6e3da8f916c24bb17851324
    0434ec15828f5471578bcc606c99f38bc491e2295af7459d3e58988b7b36458c
    8feb2322e1e3268b2138ff53d92e1f96e0fd387a6c5c4a3c0362692f388c4043
    231011b8f56ed5ae807814e10c134fe5008d0e350273be50a785e661e14be122
    fed7f26a84e81f84dacdebd0e05d21c042045a83d82e483761d673dfdf807136
    b9b2d5d9ac0a413e82a46a7af12e43e4d0480f5e8930e08d692f1d767483ddda
    f310b35de3b59ac2cef910adac8ce5d1103384b10ac5b30c252cb4d6ccf10977
    ''';
  Message = 'Puy signs this message.';

function FromHex(const S: string): TBytes;
begin
  var Digits := S.Replace(#10, '');
  SetLength(Result, Length(Digits) div 2);
  for var I := 0 to High(Result) do
    Result[I] := StrToInt('$' + Copy(Digits, 2 * I + 1, 2));
end;

function Utf8(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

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
  var Msg := Utf8(Message);
  var Ed := TSigningKey.FromPem(TSignatureAlgorithm.saEd25519, EdPem);
  WriteLn('Ed25519 signs: ', Ed.PublicKey.Verify(Msg, Ed.Sign(Msg)));
  var Rsa := TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, RsaPem);
  WriteLn('RSA PKCS#1 v1.5 signs: ', Rsa.PublicKey.Verify(Msg, Rsa.Sign(Msg)));
  WriteLn('ECDSA verifies: ', TVerifyingKey.FromPem(TSignatureAlgorithm.saEcdsaP256Sha256,
    P256Pub).Verify(Msg, FromHex(P256Sig)));
  WriteLn('PSS verifies: ', TVerifyingKey.FromPem(TSignatureAlgorithm.saRsaPssSha256,
    RsaPub).Verify(Msg, FromHex(RsaPssSig)));

  Check('generate Ed25519', procedure
    begin
      TSigningKey.Generate(TSignatureAlgorithm.saEd25519);
    end);
  Check('generate ECDSA', procedure
    begin
      TSigningKey.Generate(TSignatureAlgorithm.saEcdsaP384Sha384);
    end);
  Check('read an ECDSA private key', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEcdsaP256Sha256, P256Pem);
    end);
  // The RSA key is read; only signing with PSS needs random numbers
  var Pss := TSigningKey.FromPem(TSignatureAlgorithm.saRsaPssSha256, RsaPem);
  Check('sign with PSS', procedure
    begin
      Pss.Sign(Utf8(Message));
    end);
end.
