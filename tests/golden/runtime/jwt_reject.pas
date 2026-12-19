// puy-test: log-level=info;puy.auth=debug, random=1234567890123
program JwtReject;

// Rejects input at each verification stage, preserving the caller's claims on failure.
// The Debug log identifies the stage without including tokens or claims. Construction and key
// registration check arguments in the documented order.

uses
  Puy.Crypto, Puy.Jwt, Puy.Logging, Puy.Testing, System.JSON, System.NetEncoding, System.SysUtils;

const
  Header = '{"alg":"HS256","kid":"k1"}';
  Payload = '{"iss":"issuer","aud":"api","exp":1700000060,"sub":"alice"}';
  Prefix = '{"iss":"issuer","aud":"api","sub":"alice"';
  Secret = '0123456789abcdef0123456789abcdef';

var
  Key: TBytes;
  Verifier: TJwtVerifier;
  Capture: TLogCapture;

function Encode(const Text: string): string;
begin
  Result := TNetEncoding.Base64URL.EncodeBytesToString(TEncoding.UTF8.GetBytes(Text));
end;

function HmacToken(const Input: string; const SigningKey: TBytes): string;
begin
  var Tag := THmac.Compute(THashAlgorithm.haSHA256, SigningKey, TEncoding.ASCII.GetBytes(Input));
  Result := Input + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Tag);
end;

function Token(const Head, Body: string): string;
begin
  Result := HmacToken(Encode(Head) + '.' + Encode(Body), Key);
end;

// The tested fields have unused low bits in the last sextet. Set the lowest one.
function SetUnusedBit(const Text: string): string;
const
  Alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
begin
  var Last := Length(Text);
  var Sextet := Pos(Text[Last], Alphabet);
  Result := Copy(Text, 1, Last - 1) + Alphabet[Sextet + 1];
end;

procedure Check(const LabelText, Text: string);
begin
  Capture.Clear;
  var Original := TJSONObject.Create;
  var Claims := Original;
  var Passed := Verifier.Verify(Text, Claims);
  Write(LabelText, ': ', Passed, ' claims unchanged=', Claims = Original);
  for var RecordItem in Capture.Records do
  begin
    Write(' ', RecordItem.Logger, ' ', Ord(RecordItem.Level), ': ', RecordItem.Message);
    for var Field in RecordItem.Fields do
      Write(' ', Field.Key, '=', Field.Value.ToString);
  end;
  WriteLn;
end;

procedure CheckHeader(const LabelText, Head: string);
begin
  Check(LabelText, Token(Head, Payload));
end;

procedure CheckPayload(const LabelText, Body: string);
begin
  Check(LabelText, Token(Header, Body));
end;

procedure ShowError(const Action: TProc);
begin
  try
    Action();
    WriteLn('no error');
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  TTestClock.Freeze(TInstant.FromUnixSeconds(1700000000));
  Key := TEncoding.ASCII.GetBytes(Secret);
  Capture := TLogCapture.Create;
  TLog.SetHandler(Capture);

  var Options := TJwtVerifyOptions.Default;
  Options.ClockSkew := 0;
  var Good := Token(Header, Payload);
  Options.MaxTokenLength := Length(Good);
  Options.Issuer := 'issuer';
  Options.Audience := 'api';
  Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('k1', THashAlgorithm.haSHA256, Key);
  Check('exact length limit', Good);
  // Keep the same valid token and make only the configured limit smaller.
  Dec(Options.MaxTokenLength);
  Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('k1', THashAlgorithm.haSHA256, Key);
  Check('one past length limit', Good);

  Options.MaxTokenLength := 8192;
  Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('k1', THashAlgorithm.haSHA256, Key);
  Check('two fields', 'a.b');
  Check('four fields', Good + '.');
  Check('padding', Good + '=');
  Check('plus', 'AA.AA.+A');
  Check('slash', 'AA.AA./A');
  Check('whitespace', 'AA.AA.A ');
  Check('remainder 1', 'AA.AA.A');
  // Two trailing spaces make the 28-byte header's Base64URL remainder 2. Sign that exact
  // encoded header with one unused bit set. A 32-byte HS256 tag has remainder 3.
  var NoncanonicalHeader := SetUnusedBit(Encode(Header + '  '));
  Check('noncanonical remainder 2', HmacToken(NoncanonicalHeader + '.' + Encode(Payload), Key));
  Check('noncanonical remainder 3', SetUnusedBit(Good));

  CheckHeader('malformed JSON', '{');
  CheckHeader('array header', '[]');
  CheckHeader('duplicate header key', '{"alg":"HS256","alg":"HS256"}');
  CheckHeader('BOM in header', #$FEFF + Header);
  CheckHeader('unpaired surrogate in header', '{"alg":"HS256","ignored":"\uD800"}');
  CheckHeader('missing alg', '{}');
  CheckHeader('numeric alg', '{"alg":256}');
  CheckHeader('critical extension', '{"alg":"HS256","crit":null}');
  CheckHeader('numeric kid', '{"alg":"HS256","kid":1}');

  CheckHeader('none', '{"alg":"none","kid":"k1"}');
  CheckHeader('RSA with HMAC key', '{"alg":"RS256","kid":"k1"}');
  CheckHeader('ML-DSA-44', '{"alg":"ML-DSA-44","kid":"k1"}');
  CheckHeader('unknown kid', '{"alg":"HS256","kid":"K1"}');
  CheckHeader('wrong alg case', '{"alg":"hs256","kid":"k1"}');
  var P256 := TSigningKey.Generate(TSignatureAlgorithm.saEcdsaP256Sha256);
  Verifier.AddKey('ec', P256.PublicKey);
  var Mismatch := Encode('{"alg":"ES384","kid":"ec"}') + '.' + Encode(Payload);
  var EcdsaSignature := P256.Sign(TEncoding.ASCII.GetBytes(Mismatch));
  Check('ES384 with ES256 key', Mismatch + '.' +
    TNetEncoding.Base64URL.EncodeBytesToString(EcdsaSignature));
  CheckHeader('missing kid with two keys', '{"alg":"HS256"}');

  var Fields := Good.Split(['.']);
  var Signature := TNetEncoding.Base64URL.DecodeStringToBytes(Fields[2]);
  var Changed := Copy(Signature, 0, Length(Signature));
  Changed[0] := Changed[0] xor 1;
  var Input := Fields[0] + '.' + Fields[1] + '.';
  Check('one changed signature byte', Input + TNetEncoding.Base64URL.EncodeBytesToString(Changed));
  Check('wrong signing key', HmacToken(Fields[0] + '.' + Fields[1],
    TEncoding.ASCII.GetBytes(Secret + 'x')));
  Check('empty signature', Input);
  Check('truncated signature', Input +
    TNetEncoding.Base64URL.EncodeBytesToString(Copy(Signature, 0, 31)));

  CheckPayload('array payload', '[]');
  CheckPayload('BOM in payload', #$FEFF + Payload);
  CheckPayload('duplicate payload key', Prefix + ',"exp":1700000060,"sub":"alice"}');
  CheckPayload('unpaired surrogate in payload', Prefix + ',"exp":1700000060,"x":"\uD800"}');
  var BadUtf8 := 'wA'; // One byte, C0, is forbidden in UTF-8.
  Check('invalid UTF-8 payload', HmacToken(Fields[0] + '.' + BadUtf8, Key));
  CheckPayload('missing exp', Prefix + '}');
  CheckPayload('string exp', Prefix + ',"exp":"1700000060"}');
  CheckPayload('exact expiry', Prefix + ',"exp":1700000000}');
  CheckPayload('exact fractional expiry', Prefix + ',"exp":1700000000.0}');
  CheckPayload('double overflow', Prefix + ',"exp":1e400}');
  CheckPayload('integer overflow', Prefix + ',"exp":9223372036854775808}');
  CheckPayload('future nbf', Prefix + ',"exp":1700000060,"nbf":1700000000.001}');
  CheckPayload('future iat', Prefix + ',"exp":1700000060,"iat":1700000001}');
  CheckPayload('null nbf', Prefix + ',"exp":1700000060,"nbf":null}');
  CheckPayload('string iat', Prefix + ',"exp":1700000060,"iat":"1700000000"}');

  CheckPayload('missing iss', '{"aud":"api","exp":1700000060,"sub":"alice"}');
  CheckPayload('wrong iss', '{"iss":"Issuer","aud":"api","exp":1700000060,"sub":"alice"}');
  CheckPayload('missing aud', '{"iss":"issuer","exp":1700000060,"sub":"alice"}');
  CheckPayload('wrong aud', '{"iss":"issuer","aud":"API","exp":1700000060,"sub":"alice"}');
  CheckPayload('aud with numeric element',
    '{"iss":"issuer","aud":["api",123],"exp":1700000060,"sub":"alice"}');
  CheckPayload('aud empty array', '{"iss":"issuer","aud":[],"exp":1700000060,"sub":"alice"}');
  CheckPayload('missing sub', '{"iss":"issuer","aud":"api","exp":1700000060}');
  CheckPayload('empty sub', '{"iss":"issuer","aud":"api","exp":1700000060,"sub":""}');
  CheckPayload('numeric sub', '{"iss":"issuer","aud":"api","exp":1700000060,"sub":123}');

  Options.Validate := function(Claims: TJSONObject): Boolean
    begin
      Result := False;
    end;
  Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('k1', THashAlgorithm.haSHA256, Key);
  Check('callback refusal', Good);

  var Bad := TJwtVerifyOptions.Default;
  Bad.IdentityClaim := '';
  Bad.ClockSkew := -1;
  Bad.MaxTokenLength := 0;
  ShowError(procedure begin TJwtVerifier.Create(Bad); end);
  Bad.Issuer := Options.Issuer;
  ShowError(procedure begin TJwtVerifier.Create(Bad); end);
  Bad.Audience := Options.Audience;
  ShowError(procedure begin TJwtVerifier.Create(Bad); end);
  Bad.IdentityClaim := Options.IdentityClaim;
  ShowError(procedure begin TJwtVerifier.Create(Bad); end);
  Bad.ClockSkew := 0;
  ShowError(procedure begin TJwtVerifier.Create(Bad); end);

  ShowError(procedure begin Verifier.AddKey('', nil); end);
  ShowError(procedure begin Verifier.AddKey('k1', nil); end);
  ShowError(procedure begin Verifier.AddKey('nil', nil); end);
  ShowError(procedure begin Verifier.AddKey('k1', THashAlgorithm.haSHA256, nil); end);
  ShowError(procedure begin Verifier.AddKey('short', THashAlgorithm.haSHA256, nil); end);
  ShowError(procedure begin Verifier.AddKey('short', THashAlgorithm.haSHA384, Key); end);
  ShowError(procedure begin Verifier.AddKey('short', THashAlgorithm.haSHA512, Key); end);
end.
