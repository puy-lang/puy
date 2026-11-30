program IPAddress;

uses
  System.SysUtils, Puy.Net.Sockets;

procedure RoundTrip(const S: string);
begin
  var A := TIPAddress.Parse(S);
  WriteLn(A.Family, ' ', A.ToString, ' ', A = TIPAddress.Parse(A.ToString));
end;

procedure Invalid(const S: string);
begin
  var A: TIPAddress;
  if TIPAddress.TryParse(S, A) then
    WriteLn('[', S, '] parsed as ', A.ToString)
  else
    WriteLn('[', S, '] FALSE');
end;

procedure ShowBytes(const A: TIPAddress);
begin
  var Bytes := A.GetBytes;
  for var I := 0 to High(Bytes) do
  begin
    if I > 0 then
      Write(' ');
    Write(Bytes[I]);
  end;
  WriteLn;
  WriteLn(A = TIPAddress.FromBytes(Bytes));
end;

begin
  // Round-trip punctuation, compression, equal-length runs and dotted suffixes.
  RoundTrip('1.2.3.4');
  RoundTrip('0.0.0.0');
  RoundTrip('::');
  RoundTrip('::1');
  RoundTrip('2001:DB8:0:0:1:0:0:1');
  RoundTrip('2001:db8:0:0:0:0:2:1');
  RoundTrip('::ffff:192.0.2.1');
  RoundTrip('1:0:0:2:0:0:0:3');
  RoundTrip('1:0:2:3:4:5:6:7');
  RoundTrip('2001:db8:0:0:0:0:0:0');
  RoundTrip('::192.0.2.1');
  RoundTrip('1:2:3:4:5:6:192.0.2.1');

  Invalid('256.1.1.1');
  Invalid('01.2.3.4');
  Invalid('1.2.3');
  Invalid('1.2.3.4.');
  Invalid('::1%eth0');
  Invalid('[::1]');
  Invalid('1::2::3');
  Invalid(' 1.2.3.4');
  Invalid('::1 ');
  Invalid(':::');
  Invalid('1:2:3:4:5:6:7:8::');
  Invalid('1:2:3:4:5:6:7:192.0.2.1');
  Invalid('::ffff:192.0.02.1');
  Invalid('1:2:3:4:5:6:7:');
  Invalid('');

  ShowBytes(TIPAddress.Parse('192.0.2.1'));
  ShowBytes(TIPAddress.Parse('2001:db8::abcd:1234'));

  var A := Default(TIPAddress);
  WriteLn(A = TIPAddress.Any, ' ', A.IsUnspecified, ' ', A.IsLoopback);
  A := TIPAddress.IPv6Any;
  WriteLn(A.ToString, ' ', A.IsUnspecified, ' ', A.IsLoopback);
  A := TIPAddress.Loopback;
  WriteLn(A.ToString, ' ', A.IsUnspecified, ' ', A.IsLoopback);
  A := TIPAddress.IPv6Loopback;
  WriteLn(A.ToString, ' ', A.IsUnspecified, ' ', A.IsLoopback);
  A := TIPAddress.Parse('127.255.0.2');
  WriteLn(A.IsLoopback, ' ', A <> TIPAddress.Loopback);
  var B := TIPAddress.Parse('::ffff:127.255.0.2');
  WriteLn(B.IsLoopback, ' ', B = A, ' ', B <> A);
  B := TIPAddress.FromBytes(A.GetBytes);
  WriteLn(KeyEquals(A, B), ' ', KeyHash(A) = KeyHash(B));

  try
    A := TIPAddress.Parse('x');
    WriteLn(A.ToString);
  except
    on E: EConvertError do WriteLn(E.Message);
  end;
  try
    var Bytes: TBytes;
    SetLength(Bytes, 5);
    A := TIPAddress.FromBytes(Bytes);
    WriteLn(A.ToString);
  except
    on E: EArgumentException do WriteLn(E.Message);
  end;
end.
