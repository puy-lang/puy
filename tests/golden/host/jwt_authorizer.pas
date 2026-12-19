program JwtAuthorizer;

// Authorizes a request from its subprotocol, Bearer header or enabled query, in that order.
// A malformed credential source or a refused token cannot fall through to another source.

uses
  Puy.Crypto, Puy.Jwt, Puy.Net.Http, Puy.Net.HttpServer, Puy.Testing,
  System.Classes, System.JSON, System.NetEncoding, System.SysUtils;

type
  THeadRequest = class(THttpServerRequest)
  public
    constructor Create(const Head: THttpRequestHead; const Connection: TStream);
  end;

const
  Protocol = 'Sec-WebSocket-Protocol: ';
  Bearer = 'Authorization: Bearer ';
  TicketPrefix = 'puy.ticket.';
  LineBreak = #13#10;
  Secret = '0123456789abcdef0123456789abcdef';

constructor THeadRequest.Create(const Head: THttpRequestHead; const Connection: TStream);
begin
  inherited CreateFromHead(Head, Connection);
end;

function Request(const Target, Headers: string): THttpServerRequest;
begin
  var Connection := TBytesStream.Create(TEncoding.ASCII.GetBytes('GET ' + Target +
    ' HTTP/1.1' + LineBreak + 'Host: a' + LineBreak + Headers + LineBreak));
  var Head := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
  Result := THeadRequest.Create(Head, Connection);
end;

function Encode(const Text: string): string;
begin
  Result := TNetEncoding.Base64URL.EncodeBytesToString(TEncoding.ASCII.GetBytes(Text));
end;

function Token(const Key: TBytes; const Identity: string): string;
begin
  var Input := Encode('{"alg":"HS256"}') + '.' +
    Encode('{"iss":"issuer","aud":"api","exp":1700000060,"user.id":"' + Identity + '"}');
  var Tag := THmac.Compute(THashAlgorithm.haSHA256, Key, TEncoding.ASCII.GetBytes(Input));
  Result := Input + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Tag);
end;

procedure Check(const LabelText: string; const Authorize: THttpRequestAuthorizer;
  const Target, Headers: string);
begin
  var Identity: string := '?';
  var Passed := Authorize(Request(Target, Headers), Identity);
  WriteLn(LabelText, ': ', Passed, ' [', Identity, ']');
end;

begin
  TTestClock.Freeze(TInstant.FromUnixSeconds(1700000000));
  var Key := TEncoding.ASCII.GetBytes(Secret);
  var Subprotocol := TicketPrefix + Token(Key, 'protocol-user');
  var BearerHeader := Bearer + Token(Key, 'bearer-user') + LineBreak;
  var QueryToken := Token(Key, 'query-user');
  var QueryTarget := '/chat?ticket=' + QueryToken;
  var Options := TJwtVerifyOptions.Default;
  Options.Issuer := 'issuer';
  Options.Audience := 'api';
  Options.IdentityClaim := 'user.id';
  var Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('hmac', THashAlgorithm.haSHA256, Key);
  var Authorize := Verifier.Authorizer();
  Verifier := nil;
  Check('no token', Authorize, '/chat', '');
  Check('Bearer', Authorize, '/chat', BearerHeader);
  Check('subprotocol', Authorize, '/chat', Protocol + 'chat, ' + Subprotocol + LineBreak);
  Check('subprotocol before Bearer', Authorize, '/chat',
    Protocol + Subprotocol + LineBreak + BearerHeader);
  Check('query disabled', Authorize, QueryTarget, '');

  Options.AllowQueryToken := True;
  Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('hmac', THashAlgorithm.haSHA256, Key);
  Authorize := Verifier.Authorizer();
  Check('query enabled', Authorize, QueryTarget, '');
  Check('Bearer before query', Authorize, QueryTarget, BearerHeader);
  Check('marker alone allows Bearer', Authorize, '/chat',
    Protocol + 'puy.ticket' + LineBreak + BearerHeader);
  Check('two subprotocol tokens with Bearer and query', Authorize, QueryTarget,
    Protocol + Subprotocol + LineBreak + Protocol + Subprotocol + LineBreak + BearerHeader);
  Check('empty subprotocol blocks Bearer', Authorize, QueryTarget,
    Protocol + TicketPrefix + LineBreak + BearerHeader);
  Check('invalid subprotocol blocks Bearer', Authorize, QueryTarget,
    Protocol + TicketPrefix + 'invalid' + LineBreak + BearerHeader);
  Check('invalid Bearer blocks query', Authorize, QueryTarget, Bearer + 'invalid' + LineBreak);
  Check('duplicate query tokens', Authorize, QueryTarget + '&ticket=' + QueryToken, '');
  Check('empty query token', Authorize, '/chat?ticket=', '');

  Options.Validate := function(Claims: TJSONObject): Boolean
    begin
      raise EJSONException.Create('validate raised');
    end;
  Verifier := TJwtVerifier.Create(Options);
  Verifier.AddKey('hmac', THashAlgorithm.haSHA256, Key);
  Authorize := Verifier.Authorizer();
  try
    Check('callback exception', Authorize, '/chat', BearerHeader);
  except
    on E: EJSONException do
      WriteLn('callback exception: ', E.Message);
  end;
end.
