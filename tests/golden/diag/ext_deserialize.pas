// puy-test: test-ext
// An extension class without a `native` constructor has nothing to make an instance to read
// into (E0796; `docs/spec/stdlib/Puy.Serialization/README.md` 7.2, `docs/spec/extensions.md`
// 2.2), with or without methods. Writing one, and reading one whose `native` constructor takes no
// arguments, are fine.
program ExtDeserialize;

uses Puy.Json, TestExt;

type
  TTicketBox = record
    Ticket: TTicket;
  end;
  TTokenBox = record
    Token: TToken;
  end;
  TGaugeBox = record
    Gauge: TGauge;
  end;

begin
  var A := TJson.Deserialize<TTicketBox>('{"Ticket":{}}');
  var B := TJson.Deserialize<TTokenBox>('{"Token":{}}');
  var C := TJson.Deserialize<TGaugeBox>('{"Gauge":{}}');
  WriteLn(TJson.Serialize<TTicketBox>(A));
end.
