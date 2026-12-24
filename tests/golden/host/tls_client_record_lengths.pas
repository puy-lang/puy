// puy-test: native-only, tls, test-ext, test-net=native
// One read of the socket can decrypt to more plaintext than rustls buffers (16 KiB), depending on
// the record length. The content must arrive whole. The server sends all the records at once, so
// that the reads of the socket are full ones.
program tls_client_record_lengths;

uses System.SysUtils, System.Classes, Puy.Net.Tls, TestExt.Tls;

procedure Check(RecordLength, BufferSize: Integer);
begin
  var Port := StartTlsServer('records-' + IntToStr(RecordLength));
  var Tls := TTlsStream.Connect('localhost', Word(Port));
  Tls.Handshake;
  var Buffer: TBytes;
  SetLength(Buffer, BufferSize);
  var Total := 0;
  var Wrong := 0;
  while True do
  begin
    var N := Tls.Read(Buffer, BufferSize);
    if N = 0 then
      Break;
    for var I := 0 to N - 1 do
      if Buffer[I] <> (Total + I) mod 251 then
        Inc(Wrong);
    Inc(Total, N);
  end;
  Tls.Close;
  WriteLn(RecordLength, ' ', BufferSize, ': ', Total, ' ', Wrong);
end;

begin
  var RecordLengths: TArray<Integer> := [500, 2000, 3000, 4000, 6000, 10000, 12000, 16384];
  for var RecordLength in RecordLengths do
    Check(RecordLength, 65536);
  Check(6000, 1000);
end.
