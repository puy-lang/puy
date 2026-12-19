// puy-test: log-level=info;puy.auth=debug, random=12345
program AuthTicketsRefused;

// Verify refuses a ticket that is malformed, signed for another audience, under a pair of
// algorithm and key id the checker does not have, expired, or used before, and logs why at
// Debug under puy.auth; the arguments of Create, Hmac, Ed25519 and Issue are checked
// (docs/spec/stdlib/Puy.Net.AuthTickets/README.md 3 to 7, 9). The source of random numbers is
// fixed, so every issued ticket has the same nonce: the checks that are not about the replay
// table use a table that lets everything through, and the replay table is checked with tickets
// made here, under a signer of the application's own.

uses
  System.SysUtils, System.NetEncoding, Puy.Crypto, Puy.Logging, Puy.Net.AuthTickets, Puy.Testing;

type
  // A signer of the application's own: the signature is the data's bytes reversed (a toy).
  TReverseSigner = class(TRefObject, IAuthTicketSigner)
  private
    FAlgorithm: string;
    FEmpty: Boolean;
  public
    constructor Create(const Algorithm: string; Empty: Boolean = False);
    function Algorithm: string;
    function KeyId: string;
    function CanSign: Boolean;
    function Sign(const Data: TBytes): TBytes;
    function Verify(const Data, Signature: TBytes): Boolean;
  end;

  // A table of nonces that lets everything through and prints what it is given (if Show).
  TOpenStore = class(TRefObject, IAuthTicketReplayStore)
  private
    FShow: Boolean;
  public
    constructor Create(Show: Boolean);
    function TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
  end;

constructor TReverseSigner.Create(const Algorithm: string; Empty: Boolean);
begin
  inherited Create;
  FAlgorithm := Algorithm;
  FEmpty := Empty;
end;

function TReverseSigner.Algorithm: string;
begin
  Result := FAlgorithm;
end;

function TReverseSigner.KeyId: string;
begin
  Result := 'k';
end;

function TReverseSigner.CanSign: Boolean;
begin
  Result := True;
end;

function TReverseSigner.Sign(const Data: TBytes): TBytes;
begin
  Result := nil;
  if FEmpty then
    Exit;
  SetLength(Result, Length(Data));
  for var I := 0 to High(Data) do
    Result[I] := Data[High(Data) - I];
end;

function TReverseSigner.Verify(const Data, Signature: TBytes): Boolean;
begin
  Result := TCrypto.SecureEquals(Sign(Data), Signature);
end;

constructor TOpenStore.Create(Show: Boolean);
begin
  inherited Create;
  FShow := Show;
end;

function TOpenStore.TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
begin
  if FShow then
    WriteLn('  store: nonce of ', Length(Nonce), ' characters until ',
    TInstant.FromUnixMillis(ExpiresAt).ToString);
  Result := True;
end;

const
  // 2027-01-01T00:00:00Z
  Start = 1798761600;

var
  Capture: TLogCapture;
  Key: TBytes;
  Key2: TBytes;

// Verifies Ticket for Audience and prints the answer and the reasons logged.
procedure Check(const Tickets: TAuthTickets; const Ticket, Audience: string);
begin
  Capture.Clear;
  var Identity: string := '?';
  var Ok := Tickets.Verify(Ticket, Audience, Identity);
  Write('  ', Ok, ' [', Identity, ']');
  for var R in Capture.Records do
  begin
    Write(' ', R.Logger, ' ', Ord(R.Level), ': ', R.Message);
    for var F in R.Fields do
      Write(' ', F.Key, '=', F.Value.ToString);
  end;
  WriteLn;
end;

// An hs256 checker whose table lets everything through.
function Hs256(const KeyId: string; const K: TBytes): TAuthTickets;
begin
  Result := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, KeyId, K)],
    TAuthTicketOptions.Default, TOpenStore.Create(False));
end;

// A ticket of TReverseSigner('x-reverse') with a nonce of 16 bytes NonceByte.
function Craft(const Identity: string; Expires: Int64; NonceByte: Byte;
  const Audience: string): string;
begin
  var Nonce: TBytes;
  SetLength(Nonce, 16);
  for var I := 0 to 15 do
    Nonce[I] := NonceByte;
  var Prefix := 'x-reverse.k.' +
    TNetEncoding.Base64URL.EncodeBytesToString(TEncoding.UTF8.GetBytes(Identity)) + '.' +
    IntToStr(Expires) + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Nonce);
  var Signer := TReverseSigner.Create('x-reverse');
  Result := Prefix + '.' + TNetEncoding.Base64URL.EncodeBytesToString(
    Signer.Sign(TEncoding.UTF8.GetBytes('puy-ticket'#10 + Audience + #10 + Prefix)));
end;

// An x-reverse checker with the memory table.
function Reverse(Lifetime: Integer = 30000; MaxReplayEntries: Integer = 100000): TAuthTickets;
begin
  var Options := TAuthTicketOptions.Default;
  Options.Lifetime := Lifetime;
  Options.MaxReplayEntries := MaxReplayEntries;
  Result := TAuthTickets.Create([TReverseSigner.Create('x-reverse')], Options);
end;

function WithLifetime(const K: TBytes; Lifetime: Integer): TAuthTickets;
begin
  var Options := TAuthTicketOptions.Default;
  Options.Lifetime := Lifetime;
  Result := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', K)],
    Options, TOpenStore.Create(False));
end;

// Replaces the field Index (0 to 5) of Ticket by Value.
function WithField(const Ticket: string; Index: Integer; const Value: string): string;
begin
  var Fields := Ticket.Split(['.']);
  Fields[Index] := Value;
  Result := string.Join('.', Fields);
end;

procedure Raises(const Name: string; const Action: TProc);
begin
  try
    Action;
    WriteLn('  ', Name, ': no exception');
  except
    on E: Exception do
      WriteLn('  ', Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  TTestClock.Freeze(TInstant.FromUnixSeconds(Start));
  Capture := TLogCapture.Create;
  TLog.SetHandler(Capture);
  SetLength(Key, 32);
  SetLength(Key2, 32);
  for var I := 0 to 31 do
  begin
    Key[I] := I;
    Key2[I] := 100 + I;
  end;

  WriteLn('-- shape');
  var Tickets := Hs256('k', Key);
  var Good := Tickets.Issue('user-1', '/chat');
  Check(Tickets, '', '/chat');
  Check(Tickets, Copy(Good, 1, Good.LastIndexOf('.')), '/chat');
  Check(Tickets, Good + '.x', '/chat');
  Check(Tickets, WithField(Good, 0, 'HS256'), '/chat');
  Check(Tickets, WithField(Good, 0, 'abcdefghijklmnopq'), '/chat');
  Check(Tickets, WithField(Good, 1, 'a+b'), '/chat');
  Check(Tickets, WithField(Good, 1, StringOfChar('k', 33)), '/chat');
  Check(Tickets, WithField(Good, 2, 'dXNlci0x='), '/chat');
  // 0xFF is not UTF-8
  Check(Tickets, WithField(Good, 2, '_w'), '/chat');
  // 257 bytes of identity
  Check(Tickets, WithField(Good, 2, StringOfChar('A', 343)), '/chat');
  Check(Tickets, WithField(Good, 3, '0' + Good.Split(['.'])[3]), '/chat');
  Check(Tickets, WithField(Good, 3, '17987616O0'), '/chat');
  Check(Tickets, WithField(Good, 3, '123456789012'), '/chat');
  // The same 16 bytes as AAECAwQFBgcICQoLDA0ODw, spelled with other unused bits
  Check(Tickets, WithField(Good, 4, 'AAECAwQFBgcICQoLDA0ODx'), '/chat');
  // 15 bytes
  Check(Tickets, WithField(Good, 4, 'AAECAwQFBgcICQoLDA0O'), '/chat');
  Check(Tickets, WithField(Good, 5, ''), '/chat');
  Check(Tickets, WithField(Good, 5, Good.Split(['.'])[5] + '='), '/chat');
  Check(Tickets, WithField(Good, 5, StringOfChar('A', 684)), '/chat');
  Check(Tickets, Good, '/chat');

  WriteLn('-- audience');
  var ForChat := Tickets.Issue('user-2', '/chat');
  Check(Tickets, ForChat, '/admin');
  Check(Tickets, ForChat, '/chat ');
  Check(Tickets, ForChat, '/chat');

  WriteLn('-- pairs of algorithm and key id');
  // The same key under hs384
  var Ticket384 := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA384, 'k',
    Key)]).Issue('user-3', '/chat');
  Check(Tickets, Ticket384, '/chat');
  // The key id of another key the checker has: the signature covers the key id
  var Two := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'a', Key),
    TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'b', Key2)]);
  var FromA := Two.Issue('user-4', '/chat');
  Check(Two, WithField(FromA, 1, 'b'), '/chat');
  Check(Two, FromA, '/chat');
  // An Ed25519 public key used as the key of an HMAC: the checker has no (hs256, ed) pair
  var Private := TSigningKey.Generate(TSignatureAlgorithm.saEd25519);
  var Public := Private.PublicKey;
  var EdChecker := TAuthTickets.Create([TAuthTicketSigners.Ed25519('ed', Public)]);
  var Forged := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'ed',
    Public.ExportSpki)]).Issue('admin', '/chat');
  Check(EdChecker, Forged, '/chat');
  // Another Ed25519 key under the same key id (the key of RFC 8032 7.1 TEST 1: Generate gives
  // the same key each time from the fixed source of random numbers)
  var OtherKey := TSigningKey.FromPkcs8(TSignatureAlgorithm.saEd25519,
    TNetEncoding.Base64.DecodeStringToBytes(
    'MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g'));
  var Other := TAuthTickets.Create([TAuthTicketSigners.Ed25519('ed', OtherKey)]).Issue('admin',
    '/chat');
  Check(EdChecker, Other, '/chat');
  // Rotation: a new key first issues, the old one still checks
  var Rotated := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'new',
    Key2), TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key)]);
  Check(Rotated, Tickets.Issue('user-5', '/chat'), '/chat');
  WriteLn('  issued under ', Rotated.Issue('user-5', '/chat').Split(['.'])[1]);
  // A signer of the application's own
  var Custom := TAuthTickets.Create([TReverseSigner.Create('x-reverse')]);
  var CustomTicket := Custom.Issue('user-6', '/chat');
  WriteLn('  ', CustomTicket.Split(['.'])[0]);
  Check(Custom, CustomTicket, '/chat');

  WriteLn('-- expiry (lifetime 30 s, clock skew 5 s)');
  var A := Tickets.Issue('user-7', '/chat');
  var B := Tickets.Issue('user-8', '/chat');
  WriteLn('  expires ', TInstant.FromUnixSeconds(StrToInt64(A.Split(['.'])[3])).ToString);
  TTestClock.Advance(35000);
  Check(Tickets, A, '/chat');
  TTestClock.Advance(1);
  Check(Tickets, B, '/chat');
  TTestClock.SetNow(TInstant.FromUnixSeconds(Start));
  // Issued with a longer lifetime than the checker allows (with the skew, 35 s)
  Check(Tickets, WithLifetime(Key, 35000).Issue('user-9', '/chat'), '/chat');
  Check(Tickets, WithLifetime(Key, 36000).Issue('user-9', '/chat'), '/chat');
  Check(Tickets, WithLifetime(Key, 300000).Issue('user-9', '/chat'), '/chat');

  WriteLn('-- the replay table');
  var Memory := Reverse;
  var Ticket := Craft('user-10', Start + 30, 1, '/chat');
  // Refused for another audience first: refusals before the table do not use the nonce
  Check(Memory, Ticket, '/admin');
  Check(Memory, Ticket, '/chat');
  Check(Memory, Ticket, '/chat');
  // Another ticket with the same nonce
  Check(Memory, Craft('user-11', Start + 20, 1, '/chat'), '/chat');
  Check(Memory, Craft('user-11', Start + 20, 2, '/chat'), '/chat');
  // A table of the application's own decides
  var Open := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key)],
    TAuthTicketOptions.Default, TOpenStore.Create(True));
  Ticket := Open.Issue('user-12', '/chat');
  Check(Open, Ticket, '/chat');
  Check(Open, Ticket, '/chat');
  // A full memory table refuses new tickets until the old ones expire
  var Small := Reverse(300000, 2);
  Check(Small, Craft('long', Start + 300, 10, '/chat'), '/chat');
  Check(Small, Craft('short-1', Start + 1, 11, '/chat'), '/chat');
  Check(Small, Craft('short-2', Start + 1, 12, '/chat'), '/chat');
  // short-1 expired (1 s and the skew of 5 s); long is first in the table and still valid
  TTestClock.Advance(6001);
  Check(Small, Craft('short-3', Start + 10, 13, '/chat'), '/chat');
  Check(Small, Craft('short-4', Start + 10, 14, '/chat'), '/chat');
  // short-3, added after the last sweep, expired (10 s and the skew): long is still first
  TTestClock.Advance(9000);
  Check(Small, Craft('short-5', Start + 30, 15, '/chat'), '/chat');
  TTestClock.SetNow(TInstant.FromUnixSeconds(Start));
  // Expired entries at the front are forgotten as the table is used
  var Front := Reverse(30000, 2);
  Check(Front, Craft('a', Start + 7, 20, '/chat'), '/chat');
  Check(Front, Craft('b', Start + 7, 21, '/chat'), '/chat');
  Check(Front, Craft('c', Start + 7, 22, '/chat'), '/chat');
  // a and b expired (7 s and the skew)
  TTestClock.Advance(12001);
  Check(Front, Craft('d', Start + 20, 23, '/chat'), '/chat');
  TTestClock.SetNow(TInstant.FromUnixSeconds(Start));

  WriteLn('-- arguments');
  var Key31: TBytes;
  SetLength(Key31, 31);
  Raises('Hmac with 31 bytes',
    procedure begin TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key31) end);
  Raises('Hmac with an empty key id',
    procedure begin TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, '', Key) end);
  Raises('Hmac with a key id with .',
    procedure begin TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'a.b', Key) end);
  Raises('Ed25519 with a P-256 key',
    procedure
    begin
      TAuthTicketSigners.Ed25519('k', TSigningKey.Generate(TSignatureAlgorithm.saEcdsaP256Sha256))
    end);
  Raises('Ed25519 with a P-256 public key',
    procedure
    begin
      TAuthTicketSigners.Ed25519('k',
        TSigningKey.Generate(TSignatureAlgorithm.saEcdsaP256Sha256).PublicKey)
    end);
  Raises('Sign with a public key',
    procedure begin TAuthTicketSigners.Ed25519('k', Public).Sign([1, 2]) end);
  var NoSigners: TArray<IAuthTicketSigner> := nil;
  Raises('Create with no signers', procedure begin TAuthTickets.Create(NoSigners) end);
  var NilSigner: IAuthTicketSigner := nil;
  Raises('Create with nil', procedure begin TAuthTickets.Create([NilSigner]) end);
  Raises('Create with the algorithm HS256',
    procedure begin TAuthTickets.Create([TReverseSigner.Create('HS256')]) end);
  Raises('Create with two (hs256, k)',
    procedure
    begin
      TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key),
        TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key2)])
    end);
  var Bounds: TArray<Integer> := [999, 1000, 300000, 300001];
  for var Lifetime in Bounds do
    Raises('Lifetime ' + IntToStr(Lifetime), procedure begin WithLifetime(Key, Lifetime) end);
  var Skews: TArray<Integer> := [-1, 0, 300000, 300001];
  for var Skew in Skews do
    Raises('ClockSkew ' + IntToStr(Skew),
      procedure
      begin
        var O := TAuthTicketOptions.Default;
        O.ClockSkew := Skew;
        TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key)], O);
      end);
  Raises('MaxReplayEntries 0',
    procedure
    begin
      var O := TAuthTicketOptions.Default;
      O.MaxReplayEntries := 0;
      TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'k', Key)], O);
    end);
  Raises('Issue with a public key first',
    procedure begin EdChecker.Issue('a', '/chat') end);
  Raises('Issue 256 bytes of identity',
    procedure begin Tickets.Issue(StringOfChar('a', 256), '/chat') end);
  Raises('Issue 257 bytes of identity',
    procedure begin Tickets.Issue(StringOfChar('a', 255) + 'é', '/chat') end);
  Raises('Issue an unpaired surrogate',
    procedure begin Tickets.Issue('a' + #$D800, '/chat') end);
  Raises('Issue with an empty signature',
    procedure begin TAuthTickets.Create([TReverseSigner.Create('x-empty', True)]).Issue('a', '/') end);
end.
