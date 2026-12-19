// puy-test: random=12345
program AuthTicketsRequests;

// TAuthTickets.ReadToken takes the token of a request from the subprotocol puy.ticket.<token>
// first and else, when the query is allowed, from the query's ticket, and fails on two or more
// where it reads; VerifyRequest and Authorizer check that token and follow AllowQueryTicket
// (docs/spec/stdlib/Puy.Net.AuthTickets/README.md 5, 6).

uses
  System.SysUtils, System.Classes, Puy.Net.Http, Puy.Net.HttpServer, Puy.Net.AuthTickets,
  Puy.Crypto, Puy.Testing;

type
  // A request made from a head, as a server of another protocol makes it.
  THeadRequest = class(THttpServerRequest)
  public
    constructor Create(const Head: THttpRequestHead; const Connection: TStream);
  end;

type
  TOpenStore = class(TRefObject, IAuthTicketReplayStore)
  public
    function TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
  end;

function TOpenStore.TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
begin
  Result := True;
end;

constructor THeadRequest.Create(const Head: THttpRequestHead; const Connection: TStream);
begin
  inherited CreateFromHead(Head, Connection);
end;

// A request for Target with the header lines Headers.
function MakeRequest(const Target, Headers: string): THttpServerRequest;
begin
  var Connection := TBytesStream.Create(TEncoding.UTF8.GetBytes('GET ' + Target +
    ' HTTP/1.1'#13#10'Host: a'#13#10 + Headers + #13#10));
  var Head := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
  Result := THeadRequest.Create(Head, Connection);
end;

procedure Read(const Target, Headers: string; AllowQuery: Boolean = True);
begin
  var Token: string := '?';
  var Ok := TAuthTickets.ReadToken(MakeRequest(Target, Headers), AllowQuery, Token);
  WriteLn('  ', Ok, ' [', Token, ']');
end;

procedure Show(Ok: Boolean; const Identity: string);
begin
  WriteLn('  ', Ok, ' [', Identity, ']');
end;

const
  Protocol = 'Sec-WebSocket-Protocol: ';

begin
  WriteLn('-- ReadToken: the subprotocol');
  Read('/chat', Protocol + 'chat, puy.ticket.abc, puy.ticket'#13#10);
  // Across two headers, with spaces and tabs
  Read('/chat', Protocol + 'chat'#13#10 + Protocol + ' '#9'puy.ticket.a-b_c.d'#9' ,puy.ticket'#13#10);
  // Before the query, which is not read then (even with two tickets)
  Read('/chat?ticket=q1&ticket=q2', Protocol + 'puy.ticket.sub'#13#10);
  Read('/chat', Protocol + 'puy.ticket.one, puy.ticket.two'#13#10);
  Read('/chat?ticket=q', Protocol + 'puy.ticket.one'#13#10 + Protocol + 'puy.ticket.two'#13#10);
  Read('/chat', Protocol + 'puy.ticket.'#13#10);
  // Only the exact prefix counts; the marker alone is no ticket
  Read('/chat', Protocol + 'PUY.TICKET.x, puy.ticket, puy.ticketx'#13#10);
  Read('/chat', Protocol + 'puy.ticket'#13#10, False);

  WriteLn('-- ReadToken: the query');
  Read('/chat?ticket=abc', '');
  Read('/chat?a=1&ticket=a%2Db%5Fc&b=2', '');
  Read('/chat?tick%65t=v', '');
  Read('/chat?ticket=abc', '', False);
  Read('/chat?ticket=a&ticket=b', '');
  Read('/chat?ticket=', '');
  Read('/chat?ticket', '');
  // A pair that cannot be decoded is skipped
  Read('/chat?ticket=%zz&ticket=ok', '');
  Read('/chat?other=1', '');
  Read('/chat', '');

  WriteLn('-- VerifyRequest and Authorizer');
  TTestClock.Freeze(TInstant.FromUnixSeconds(1798761600));
  var Key: TBytes;
  SetLength(Key, 32);
  // The source of random numbers is fixed, so the issued tickets share a nonce: the table lets
  // everything through
  var Tickets := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'default',
    Key)], TAuthTicketOptions.Default, TOpenStore.Create);
  var Identity: string := '?';
  Show(Tickets.VerifyRequest(MakeRequest('/chat', Protocol + 'chat, puy.ticket.' +
    Tickets.Issue('sub-user', '/chat') + ', puy.ticket'#13#10), '/chat', Identity), Identity);
  Show(Tickets.VerifyRequest(MakeRequest('/chat?ticket=' + Tickets.Issue('query-user', '/chat'),
    ''), '/chat', Identity), Identity);
  // For another audience
  Show(Tickets.VerifyRequest(MakeRequest('/chat?ticket=' + Tickets.Issue('query-user', '/chat'),
    ''), '/events', Identity), Identity);
  Show(Tickets.VerifyRequest(MakeRequest('/chat', ''), '/chat', Identity), Identity);
  var Authorize := Tickets.Authorizer('/events');
  Identity := '?';
  Show(Authorize(MakeRequest('/events?ticket=' + Tickets.Issue('sse-user', '/events'), ''),
    Identity), Identity);
  Identity := '?';
  Show(Authorize(MakeRequest('/events?ticket=' + Tickets.Issue('sse-user', '/chat'), ''),
    Identity), Identity);

  WriteLn('-- AllowQueryTicket = False');
  var Options := TAuthTicketOptions.Default;
  Options.AllowQueryTicket := False;
  var NoQuery := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'default',
    Key)], Options);
  Show(NoQuery.VerifyRequest(MakeRequest('/chat?ticket=' + NoQuery.Issue('query-user', '/chat'),
    ''), '/chat', Identity), Identity);
  Show(NoQuery.VerifyRequest(MakeRequest('/chat', Protocol + 'puy.ticket.' +
    NoQuery.Issue('sub-user', '/chat') + #13#10), '/chat', Identity), Identity);
end.
