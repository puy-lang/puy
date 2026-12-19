// puy-test: random=1234567890123
program JwtVerify;

// Verifies all supported algorithms, selects keys, checks NumericDate boundaries and passes
// the parsed claims to the application. The RSA fixture is from crypto_sign.pas.

uses
  Puy.Crypto, Puy.Jwt, Puy.Testing, System.JSON, System.NetEncoding, System.SysUtils;

const
  Payload = '{"iss":"issuer","aud":"api","exp":1700000060,"sub":"alice"}';
  HsHeader = '{"alg":"HS256","kid":"hmac"}';
  HsSecret = '0123456789abcdef0123456789abcdef';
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

function Encode(const Text: string): string;
begin
  Result := TNetEncoding.Base64URL.EncodeBytesToString(TEncoding.UTF8.GetBytes(Text));
end;

function HmacToken(const Header, Body: string; Algorithm: THashAlgorithm;
  const Key: TBytes): string;
begin
  var Input := Encode(Header) + '.' + Encode(Body);
  var Tag := THmac.Compute(Algorithm, Key, TEncoding.ASCII.GetBytes(Input));
  Result := Input + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Tag);
end;

function AsymmetricToken(const Algorithm: string; const Key: TSigningKey): string;
begin
  var Header := '{"alg":"' + Algorithm + '","kid":"asym"}';
  var Input := Encode(Header) + '.' + Encode(Payload);
  var Signature := Key.Sign(TEncoding.ASCII.GetBytes(Input));
  Result := Input + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Signature);
end;

function Options: TJwtVerifyOptions;
begin
  Result := TJwtVerifyOptions.Default;
  Result.Issuer := 'issuer';
  Result.Audience := 'api';
end;

procedure Show(const LabelText: string; const Verifier: TJwtVerifier; const Token: string;
  const Claim: string = 'sub');
begin
  var Claims: TJSONObject := nil;
  if Verifier.Verify(Token, Claims) then
    WriteLn(LabelText, ': ', Claims.GetValue(Claim).Value, ' exp=', Claims.GetValue('exp').Value)
  else
    WriteLn(LabelText, ': refused');
end;

procedure TrySigner(const Algorithm: string; const Key: TSigningKey);
begin
  var Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('asym', Key.PublicKey);
  Show(Algorithm, Verifier, AsymmetricToken(Algorithm, Key));
end;

begin
  var Defaults := TJwtVerifyOptions.Default;
  WriteLn('defaults: [', Defaults.Issuer, '] [', Defaults.Audience, '] ', Defaults.ClockSkew,
    ' ', Defaults.MaxTokenLength, ' ', Defaults.IdentityClaim, ' ', Defaults.Validate = nil,
    ' ', Defaults.AllowQueryToken);
  TTestClock.Freeze(TInstant.FromUnixMillis(1700000000250));

  var Verifier := TJwtVerifier.Create(Options);
  var HsKey := TEncoding.ASCII.GetBytes(HsSecret);
  var HsToken := HmacToken(HsHeader, Payload, THashAlgorithm.haSHA256, HsKey);
  WriteLn('HS256 vector: ', HsToken);
  Verifier.AddKey('hmac', THashAlgorithm.haSHA256, HsKey);
  var NoKid := HmacToken('{"alg":"HS256","typ":23,"jwk":{},"cty":null}', Payload,
    THashAlgorithm.haSHA256, HsKey);
  Show('one key, no kid', Verifier, NoKid);
  HsKey[0] := 0;
  Show('HS256 (copied key)', Verifier, HsToken);
  HsKey := TEncoding.ASCII.GetBytes(HsSecret);

  var LongKey := TEncoding.ASCII.GetBytes(HsSecret + HsSecret);
  // A differently cased key ID can coexist and be selected after a verification.
  Verifier.AddKey('HMAC', THashAlgorithm.haSHA384, LongKey);
  Show('HS384 (second key)', Verifier, HmacToken('{"alg":"HS384","kid":"HMAC"}', Payload,
    THashAlgorithm.haSHA384, LongKey));
  Show('HS256 (first key)', Verifier, HsToken);
  Verifier.AddKey('long', THashAlgorithm.haSHA512, LongKey);
  Show('HS512', Verifier, HmacToken('{"alg":"HS512","kid":"long"}', Payload,
    THashAlgorithm.haSHA512, LongKey));

  var EdKey := TSigningKey.Generate(TSignatureAlgorithm.saEd25519);
  TrySigner('EdDSA', EdKey);
  TrySigner('Ed25519', EdKey);
  TrySigner('ES256', TSigningKey.Generate(TSignatureAlgorithm.saEcdsaP256Sha256));
  TrySigner('ES384', TSigningKey.Generate(TSignatureAlgorithm.saEcdsaP384Sha384));
  TrySigner('RS256', TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, RsaPem));
  TrySigner('RS384', TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha384, RsaPem));
  TrySigner('RS512', TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha512, RsaPem));
  TrySigner('PS256', TSigningKey.FromPem(TSignatureAlgorithm.saRsaPssSha256, RsaPem));
  TrySigner('PS384', TSigningKey.FromPem(TSignatureAlgorithm.saRsaPssSha384, RsaPem));
  TrySigner('PS512', TSigningKey.FromPem(TSignatureAlgorithm.saRsaPssSha512, RsaPem));

  Show('audience array and skew', Verifier, HmacToken(HsHeader,
    '{"iss":"issuer","aud":["other","api"],"exp":1699999999,"nbf":1700000001,"sub":"alice"}',
    THashAlgorithm.haSHA256, HsKey));
  var Exact := Options;
  Exact.ClockSkew := 0;
  Verifier := TJwtVerifier.Create(Exact);
  Verifier.AddKey('hmac', THashAlgorithm.haSHA256, HsKey);
  Show('fractional expiry and exact nbf/iat', Verifier, HmacToken(HsHeader,
    '{"iss":"issuer","aud":"api","exp":1700000000.251,"nbf":1700000000.25,' +
    '"iat":1.70000000025e9,"sub":"alice"}', THashAlgorithm.haSHA256, HsKey));
  Show('saturated integer dates', Verifier, HmacToken(HsHeader,
    '{"iss":"issuer","aud":"api","exp":9223372036854775807,"nbf":-9223372036854775808,' +
    '"iat":-9223372036854775808,"sub":"alice"}', THashAlgorithm.haSHA256, HsKey));

  var Checked: TJSONObject := nil;
  var Custom := Options;
  Custom.IdentityClaim := 'user.id';
  Custom.Validate := function(Claims: TJSONObject): Boolean
    begin
      Checked := Claims;
      var Scope := Claims.GetValue('scope').Value;
      if Scope = 'raise' then
        raise EJSONException.Create('validate raised');
      Result := Scope = 'read';
    end;
  Verifier := TJwtVerifier.Create(Custom);
  Verifier.AddKey('hmac', THashAlgorithm.haSHA256, HsKey);
  var BodyStart := '{"iss":"issuer","aud":"api","exp":1700000060,"user.id":"alice",' +
    '"user":{"id":"other"},"scope":"';
  var Claims: TJSONObject := nil;
  var Passed := Verifier.Verify(HmacToken(HsHeader, BodyStart + 'read"}',
    THashAlgorithm.haSHA256, HsKey), Claims);
  WriteLn('scope and literal identity: ', Passed, ' ', Claims.GetValue('user.id').Value,
    ' callback saw same object=', Checked = Claims);
  Passed := Verifier.Verify(HmacToken(HsHeader, BodyStart + 'write"}',
    THashAlgorithm.haSHA256, HsKey), Claims);
  WriteLn('scope denied: ', Passed, ' retained=', Claims.GetValue('scope').Value);
  try
    Passed := Verifier.Verify(HmacToken(HsHeader, BodyStart + 'raise"}',
      THashAlgorithm.haSHA256, HsKey), Claims);
    WriteLn('unexpected: ', Passed);
  except
    on E: EJSONException do
      WriteLn(E.Message, ', retained=', Claims.GetValue('scope').Value);
  end;
end.
