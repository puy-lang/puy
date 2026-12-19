unit Puy.Jwt;

// Verifies signed JWT access tokens with keys configured by the application.

interface

uses
  Puy.Crypto,
  Puy.Net.HttpServer,
  System.JSON,
  System.SysUtils;

type
  TJwtVerifyOptions = record
    Issuer: string;
    Audience: string;
    ClockSkew: Integer;
    MaxTokenLength: Integer;
    IdentityClaim: string;
    Validate: TFunc<TJSONObject, Boolean>;
    AllowQueryToken: Boolean;
    class function Default: TJwtVerifyOptions; static;
  end;

  TJwtVerifier = class(TRefObject)
  private
    type
      TKey = record
        Id: string;
        AlgorithmName: string;
        VerifyingKey: TVerifyingKey;
        Hash: THashAlgorithm;
        HmacKey: TBytes;
      end;
  private
    FOptions: TJwtVerifyOptions;
    FKeys: TArray<TKey>;
    function FindKey(const KeyId: string): Integer;
    procedure CheckNewKeyId(const KeyId: string);
    function Refuse(const Reason: string): Boolean;
    function VerifyToken(
      const Token: string;
      var Claims: TJSONObject;
      var Identity: string
    ): Boolean;
    function AuthorizeRequest(const Request: THttpServerRequest; var Identity: string): Boolean;
  public
    constructor Create(const Options: TJwtVerifyOptions);
    procedure AddKey(const KeyId: string; const Key: TVerifyingKey); overload;
    procedure AddKey(const KeyId: string; Algorithm: THashAlgorithm; const Key: TBytes);
        overload;
    function Verify(const Token: string; var Claims: TJSONObject): Boolean;
    function Authorizer: THttpRequestAuthorizer;
  end;

implementation

uses
  Puy.Logging,
  Puy.Net.AuthTickets,
  System.NetEncoding,
  System.StrUtils;

const
  SignatureNames: array[TSignatureAlgorithm] of string =
      ('Ed25519', 'ES256', 'ES384', 'RS256', 'RS384', 'RS512', 'PS256', 'PS384', 'PS512');
  HmacNames: array[THashAlgorithm] of string = ('HS256', 'HS384', 'HS512');
  HmacSizes: array[THashAlgorithm] of Integer = (32, 48, 64);

function ZeroJwtVerifyOptions: TJwtVerifyOptions;
begin
  Result := Default(TJwtVerifyOptions);
end;

class function TJwtVerifyOptions.Default: TJwtVerifyOptions;
begin
  Result := ZeroJwtVerifyOptions;
  Result.ClockSkew := 60000;
  Result.MaxTokenLength := 8192;
  Result.IdentityClaim := 'sub';
end;

constructor TJwtVerifier.Create(const Options: TJwtVerifyOptions);
begin
  inherited Create;
  if Options.Issuer = '' then
    raise EArgumentException.Create('TJwtVerifier.Create: the issuer is empty');
  if Options.Audience = '' then
    raise EArgumentException.Create('TJwtVerifier.Create: the audience is empty');
  if Options.IdentityClaim = '' then
    raise EArgumentException.Create('TJwtVerifier.Create: the identity claim is empty');
  if Options.ClockSkew < 0 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TJwtVerifyOptions.ClockSkew: %d is less than 0',
      [Options.ClockSkew]
    );
  if Options.MaxTokenLength < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TJwtVerifyOptions.MaxTokenLength: %d is less than 1',
      [Options.MaxTokenLength]
    );
  FOptions := Options;
end;

function TJwtVerifier.FindKey(const KeyId: string): Integer;
begin
  for var I := 0 to High(FKeys) do
    if FKeys[I].Id = KeyId then
      Exit(I);
  Result := -1;
end;

procedure TJwtVerifier.CheckNewKeyId(const KeyId: string);
begin
  if KeyId = '' then
    raise EArgumentException.Create('TJwtVerifier.AddKey: the key id is empty');
  if FindKey(KeyId) >= 0 then
    raise EArgumentException.CreateFmt(
      'TJwtVerifier.AddKey: the key ''%s'' is already added',
      [KeyId]
    );
end;

procedure TJwtVerifier.AddKey(const KeyId: string; const Key: TVerifyingKey);
begin
  CheckNewKeyId(KeyId);
  if Key = nil then
    raise EArgumentNilException.Create('TJwtVerifier.AddKey: the key is nil');
  var Entry := Default(TKey);
  Entry.Id := KeyId;
  Entry.AlgorithmName := SignatureNames[Key.Algorithm];
  Entry.VerifyingKey := Key;
  var Index := Length(FKeys);
  SetLength(FKeys, Index + 1);
  FKeys[Index] := Entry;
end;

procedure TJwtVerifier.AddKey(const KeyId: string; Algorithm: THashAlgorithm; const Key: TBytes);
begin
  CheckNewKeyId(KeyId);
  var MinSize := HmacSizes[Algorithm];
  if Length(Key) < MinSize then
    raise EArgumentException.CreateFmt(
      'TJwtVerifier.AddKey: the HMAC key is shorter than %d bytes',
      [MinSize]
    );
  var Entry := Default(TKey);
  Entry.Id := KeyId;
  Entry.AlgorithmName := HmacNames[Algorithm];
  Entry.Hash := Algorithm;
  Entry.HmacKey := Copy(Key, 0, Length(Key));
  var Index := Length(FKeys);
  SetLength(FKeys, Index + 1);
  FKeys[Index] := Entry;
end;

function TryDecodeJwtField(const Field: string; out Data: TBytes): Boolean;
begin
  Data := nil;
  var Remainder := Length(Field) mod 4;
  if Remainder = 1 then
    Exit(False);
  // The unused bits of the final sextet must be zero in a canonical encoding.
  var LastSextet := 0;
  for var C in Field do
    case C of
      'A'..'Z': LastSextet := Ord(C) - Ord('A');
      'a'..'z': LastSextet := Ord(C) - Ord('a') + 26;
      '0'..'9': LastSextet := Ord(C) - Ord('0') + 52;
      '-': LastSextet := 62;
      '_': LastSextet := 63;
    else
      Exit(False);
    end;
  if ((Remainder = 2) and ((LastSextet and 15) <> 0)) or
      ((Remainder = 3) and ((LastSextet and 3) <> 0)) then
    Exit(False);
  try
    Data := TNetEncoding.Base64URL.DecodeStringToBytes(Field);
  except
    on EEncodingError do
      Exit(False);
  end;
  Result := True;
end;

function ReadJwtObject(const Data: TBytes): TJSONObject;
begin
  Result := nil;
  if (Length(Data) >= 3) and (Data[0] = $EF) and (Data[1] = $BB) and (Data[2] = $BF) then
    Exit;
  var Options := TJSONParseOptions.Default;
  Options.StrictUnicode := True;
  try
    var Value := TJSONValue.Parse(Data, Options);
    if Value is TJSONObject then
      Result := TJSONObject(Value);
  except
    on EJSONException do
      Exit;
    on EEncodingError do
      Exit;
  end;
end;

function SaturatingMillis(Seconds: Int64): Int64;
begin
  if Seconds > High(Int64) div 1000 then
    Exit(High(Int64));
  if Seconds < Low(Int64) div 1000 then
    Exit(Low(Int64));
  Result := Seconds * 1000;
end;

// Returns a negative value when the date is earlier than Limit, zero when it is equal,
// and a positive value when it is later.
function TryCompareJwtDate(Value: TJSONValue; Limit: Int64; out Comparison: Integer): Boolean;
begin
  Comparison := 0;
  if not (Value is TJSONNumber) then
    Exit(False);
  var Number := TJSONNumber(Value);
  try
    if Number.IsInteger then
    begin
      var Millis := SaturatingMillis(Number.AsInt64);
      Comparison := Ord(Millis > Limit) - Ord(Millis < Limit);
    end
    else
    begin
      var Millis := Number.AsDouble * 1000.0;
      var FloatLimit: Double := Limit;
      Comparison := Ord(Millis > FloatLimit) - Ord(Millis < FloatLimit);
    end;
  except
    // The JSON number accessors report out-of-range values as EJSONException.
    on EJSONException do
      Exit(False);
  end;
  Result := True;
end;

function JwtTimeRefusal(const Claims: TJSONObject; Now: Int64; Skew: Integer): string;
begin
  var Comparison: Integer;
  var Value := Claims.GetValue('exp');
  if Value = nil then
    Exit('the expiry is missing');
  if not TryCompareJwtDate(Value, Now - Skew, Comparison) then
    Exit('the expiry is not a usable number');
  if Comparison <= 0 then
    Exit('the token expired');

  Value := Claims.GetValue('nbf');
  if Value <> nil then
  begin
    if not TryCompareJwtDate(Value, Now + Skew, Comparison) then
      Exit('the not-before time is not a usable number');
    if Comparison > 0 then
      Exit('the token is not yet valid');
  end;

  Value := Claims.GetValue('iat');
  if Value <> nil then
  begin
    if not TryCompareJwtDate(Value, Now + Skew, Comparison) then
      Exit('the issue time is not a usable number');
    if Comparison > 0 then
      Exit('the token was issued in the future');
  end;
  Result := '';
end;

function MatchesJwtAudience(Value: TJSONValue; const Audience: string): Boolean;
begin
  if Value is TJSONString then
    Exit(Value.Value = Audience);
  if not (Value is TJSONArray) then
    Exit(False);

  Result := False;
  for var Item in TJSONArray(Value) do
  begin
    if not (Item is TJSONString) then
      Exit(False);
    if Item.Value = Audience then
      Result := True;
  end;
end;

function TJwtVerifier.Refuse(const Reason: string): Boolean;
begin
  TLog.Logger('puy.auth').Debug('jwt refused: ' + Reason, ['audience', FOptions.Audience]);
  Result := False;
end;

function TJwtVerifier.VerifyToken(
  const Token: string;
  var Claims: TJSONObject;
  var Identity: string
): Boolean;
begin
  if Length(Token) > FOptions.MaxTokenLength then
    Exit(Refuse('the token is too long'));
  var FirstDot := Pos('.', Token);
  var SecondDot := PosEx('.', Token, FirstDot + 1);
  if (FirstDot = 0) or (SecondDot = 0) or (PosEx('.', Token, SecondDot + 1) <> 0) then
    Exit(Refuse('the token does not have three fields'));

  var HeaderBytes: TBytes;
  var BodyBytes: TBytes;
  var Signature: TBytes;
  if not TryDecodeJwtField(Copy(Token, 1, FirstDot - 1), HeaderBytes) or
      not TryDecodeJwtField(Copy(Token, FirstDot + 1, SecondDot - FirstDot - 1), BodyBytes) or
      not TryDecodeJwtField(Copy(Token, SecondDot + 1, Length(Token) - SecondDot), Signature) then
    Exit(Refuse('a field is not canonical Base64URL'));

  var Header := ReadJwtObject(HeaderBytes);
  if Header = nil then
    Exit(Refuse('the header is not a valid JSON object'));
  var Algorithm := Header.GetValue('alg');
  if not (Algorithm is TJSONString) then
    Exit(Refuse('the header algorithm is missing or is not a string'));
  if Header.GetValue('crit') <> nil then
    Exit(Refuse('the header has a critical extension'));
  var KeyId := Header.GetValue('kid');
  var KeyIndex := -1;
  if KeyId <> nil then
  begin
    if not (KeyId is TJSONString) then
      Exit(Refuse('the header key id is not a string'));
    KeyIndex := FindKey(KeyId.Value);
  end
  else if Length(FKeys) = 1 then
    KeyIndex := 0;
  if KeyIndex < 0 then
    Exit(Refuse('no key matches the header key id'));
  var Key := FKeys[KeyIndex];
  if (Algorithm.Value <> Key.AlgorithmName) and
      not ((Key.AlgorithmName = 'Ed25519') and (Algorithm.Value = 'EdDSA')) then
    Exit(Refuse('the header algorithm does not match the key'));

  // Verify the original ASCII fields, including their separator.
  var Signed := TEncoding.ASCII.GetBytes(Copy(Token, 1, SecondDot - 1));
  var ValidSignature: Boolean;
  if Key.VerifyingKey <> nil then
    ValidSignature := Key.VerifyingKey.Verify(Signed, Signature)
  else
    ValidSignature := THmac.Verify(Key.Hash, Key.HmacKey, Signed, Signature);
  if not ValidSignature then
    Exit(Refuse('the signature does not match'));

  var Body := ReadJwtObject(BodyBytes);
  if Body = nil then
    Exit(Refuse('the payload is not a valid JSON object'));
  var Reason := JwtTimeRefusal(Body, TInstant.Now.ToUnixMillis, FOptions.ClockSkew);
  if Reason <> '' then
    Exit(Refuse(Reason));

  var Issuer := Body.GetValue('iss');
  if not (Issuer is TJSONString) or (Issuer.Value <> FOptions.Issuer) then
    Exit(Refuse('the issuer does not match'));
  if not MatchesJwtAudience(Body.GetValue('aud'), FOptions.Audience) then
    Exit(Refuse('the audience does not match'));

  var Subject := Body.GetValue(FOptions.IdentityClaim);
  if not (Subject is TJSONString) or (Subject.Value = '') then
    Exit(Refuse('the identity claim is missing, empty or is not a string'));
  // Keep the signed identity even if the application edits the claims object.
  var VerifiedIdentity := Subject.Value;
  if (FOptions.Validate <> nil) and not FOptions.Validate(Body) then
    Exit(Refuse('the application rejected the claims'));

  Claims := Body;
  Identity := VerifiedIdentity;
  Result := True;
end;

function TJwtVerifier.Verify(const Token: string; var Claims: TJSONObject): Boolean;
begin
  var Identity := '';
  Result := VerifyToken(Token, Claims, Identity);
end;

function TJwtVerifier.AuthorizeRequest(
  const Request: THttpServerRequest;
  var Identity: string
): Boolean;
const
  MissingToken = 'the request carries no token, or more than one';
begin
  Identity := '';
  var Token := '';
  if not TAuthTickets.ReadToken(Request, False, Token) then
    Exit(Refuse(MissingToken));
  if Token = '' then
    Token := Request.BearerToken;
  if (Token = '') and FOptions.AllowQueryToken then
    if not TAuthTickets.ReadToken(Request, True, Token) then
      Exit(Refuse(MissingToken));
  if Token = '' then
    Exit(Refuse(MissingToken));

  var Claims: TJSONObject := nil;
  Result := VerifyToken(Token, Claims, Identity);
end;

function TJwtVerifier.Authorizer: THttpRequestAuthorizer;
begin
  var Verifier := Self;
  Result :=
      function(const Request: THttpServerRequest; var Identity: string): Boolean
      begin
        Result := Verifier.AuthorizeRequest(Request, Identity);
      end;
end;

end.
