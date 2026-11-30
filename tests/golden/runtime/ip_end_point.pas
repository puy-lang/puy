program IPEndPoint;

// TIPEndPoint reads and writes 'address:port' with brackets around IPv6, and compares both parts.
uses
  System.SysUtils, System.Generics.Collections, Puy.Net.Sockets;

procedure Check(const S: string);
begin
  var EndPoint: TIPEndPoint;
  if TIPEndPoint.TryParse(S, EndPoint) then
    WriteLn('''', S, ''' -> ', EndPoint.ToString, ' ', EndPoint.Address.Family, ' ', EndPoint.Port)
  else
    WriteLn('''', S, ''' invalid');
end;

begin
  Check('127.0.0.1:80');
  Check('0.0.0.0:0');
  Check('192.0.2.1:65535');
  Check('[::1]:443');
  Check('[2001:DB8::1]:8080');
  Check('[::ffff:192.0.2.1]:1');
  Check('127.0.0.1');
  Check('127.0.0.1:');
  Check('127.0.0.1:65536');
  Check('127.0.0.1:080');
  Check('127.0.0.1:+80');
  Check('127.0.0.1:8 0');
  Check(' 127.0.0.1:80');
  Check('::1:80');
  Check('[::1]');
  Check('[::1]80');
  Check('[::1:80');
  Check('[127.0.0.1]:80');
  Check('[::1]:443x');
  Check('example.com:80');
  Check('');

  var A := TIPEndPoint.Create(TIPAddress.Loopback, 80);
  WriteLn(A.ToString, ' ', A = TIPEndPoint.Parse('127.0.0.1:80'), ' ',
    A <> TIPEndPoint.Parse('127.0.0.1:81'), ' ', A = TIPEndPoint.Parse('[::ffff:127.0.0.1]:80'));
  var Zero: TIPEndPoint := Default(TIPEndPoint);
  WriteLn(Zero.ToString);
  var Seen := TDictionary<TIPEndPoint, string>.Create;
  Seen.Add(A, 'a');
  Seen.AddOrSetValue(TIPEndPoint.Parse('127.0.0.1:80'), 'b');
  Seen.Add(TIPEndPoint.Parse('[::1]:80'), 'c');
  WriteLn(Seen.Count, ' ', Seen[A], ' ', Seen.ContainsKey(TIPEndPoint.Parse('127.0.0.1:81')));
  Seen.Free;
  try
    TIPEndPoint.Parse('localhost:80');
  except
    on E: EConvertError do WriteLn(E.Message);
  end;
end.
