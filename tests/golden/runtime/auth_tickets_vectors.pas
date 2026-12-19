// puy-test: random=12345
program AuthTicketsVectors;

// The test vectors of docs/spec/stdlib/Puy.Net.AuthTickets/README.md 7 (computed once with
// Python's hmac and hashlib, and an Ed25519 implementation) pass Verify at their time, and the
// tickets Issue makes pass Verify, once, with the identity they carry. Each table checks one
// issued ticket: the source of random numbers is fixed, so their nonces are the same.

uses
  System.SysUtils, Puy.Crypto, Puy.Net.AuthTickets, Puy.Testing;

function HexToBytes(const S: string): TBytes;
begin
  SetLength(Result, Length(S) div 2);
  for var I := 0 to High(Result) do
    Result[I] := StrToInt('$' + Copy(S, 2 * I + 1, 2));
end;

procedure Check(const Tickets: TAuthTickets; const Ticket, Audience: string);
begin
  var Identity: string := '?';
  var Ok := Tickets.Verify(Ticket, Audience, Identity);
  WriteLn('  ', Ok, ' [', Identity, ']');
end;

const
  Hs256Ticket = 'hs256.2026-12.dXNlci00Mg.1798761630.AAECAwQFBgcICQoLDA0ODw.' +
    'lmDl6NOB3Y-hFwHqXLkkEE5af-kDTid40cLXJgned6o';
  Ed25519Ticket = 'ed25519.auth-1.dXNlci00Mg.1798761630.AAECAwQFBgcICQoLDA0ODw.' +
    '19YyiZ-sKLCMG5IT7er7ZOTk3-XhylmCcmFIvvVy87MK_B4GUs2tR5grxj7s8m_5y-8KeZw9Tu0jeYmWCYn0Dg';
  Ed25519Seed = '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60';
  Ed25519Public = 'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a';

begin
  // 2027-01-01T00:00:10Z: 20 seconds before the vectors expire
  TTestClock.Freeze(TInstant.FromUnixSeconds(1798761610));
  var Key: TBytes;
  SetLength(Key, 32);
  for var I := 0 to 31 do
    Key[I] := I;

  WriteLn('-- hs256 vector');
  var Hs := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, '2026-12', Key)]);
  Check(Hs, Hs256Ticket, '/chat');
  // A second use is refused
  Check(Hs, Hs256Ticket, '/chat');

  WriteLn('-- ed25519 vector');
  var Public := TVerifyingKey.FromRaw(TSignatureAlgorithm.saEd25519, HexToBytes(Ed25519Public));
  var Ed := TAuthTickets.Create([TAuthTicketSigners.Ed25519('auth-1', Public)]);
  Check(Ed, Ed25519Ticket, '/chat');
  Check(Ed, Ed25519Ticket, '/chat');

  WriteLn('-- ed25519 issued from the private key of the vector');
  var Private := TSigningKey.FromPkcs8(TSignatureAlgorithm.saEd25519,
    HexToBytes('302e020100300506032b657004220420' + Ed25519Seed));
  var Issuer := TAuthTickets.Create([TAuthTicketSigners.Ed25519('auth-1', Private)]);
  var Ticket := Issuer.Issue('user-42', '/chat');
  var Fields := Ticket.Split(['.']);
  WriteLn('  ', Fields[0], ' ', Fields[1], ' ', Fields[2], ' ', Fields[3], ' nonce=',
    Length(Fields[4]), ' sig=', Length(Fields[5]));
  // Checked where only the public key is
  Check(Ed, Ticket, '/chat');
  Check(Ed, Ticket, '/chat');

  WriteLn('-- hs256, hs384 and hs512 round trips');
  for var Hash := Low(THashAlgorithm) to High(THashAlgorithm) do
  begin
    var Tickets := TAuthTickets.Create([TAuthTicketSigners.Hmac(Hash, 'k1', Key)]);
    Ticket := Tickets.Issue('ユーザー 7', '/events');
    Fields := Ticket.Split(['.']);
    WriteLn('  ', Fields[0], ' ', Fields[1], ' ', Fields[2], ' ', Fields[3], ' nonce=',
      Length(Fields[4]), ' sig=', Length(Fields[5]));
    Check(Tickets, Ticket, '/events');
  end;

  WriteLn('-- the default constructor: hs256 with the key ''default''');
  var Plain := TAuthTickets.Create(Key);
  Ticket := Plain.Issue('', '/chat');
  Fields := Ticket.Split(['.']);
  WriteLn('  ', Fields[0], ' ', Fields[1]);
  Check(Plain, Ticket, '/chat');
  // The nonce is 16 bytes of the source of random numbers (fixed by the case: 12345 repeated)
  WriteLn('  nonce ', Fields[4]);
end.
