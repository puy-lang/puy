// puy-test: test-ext
// Reading through the type information makes no instance of an extension class without a
// `native` constructor (`sekNoConstructor`; `docs/spec/stdlib/Puy.Serialization/README.md` 8.4,
// `docs/spec/extensions.md` 2.2), and calls the `native` constructor without arguments of one
// that has it, as the generated code does.
program ExtDeserializeObject;

uses System.SysUtils, Puy.Json, Puy.Serialization, TestExt;

type
  TTicketBox = class
    Ticket: TTicket;
  end;
  TGaugeBox = class
    Gauge: TGauge;
  end;

procedure Use;
begin
  try
    TJson.DeserializeObject('{"Ticket":{}}', TTicketBox).Free;
    WriteLn('made');
  except
    on E: ESerializationError do
      WriteLn(E.Message, ' ', E.Errors[0].Kind = TSerialErrorKind.sekNoConstructor);
  end;
  var Box := TJson.DeserializeObject('{"Gauge":{}}', TGaugeBox) as TGaugeBox;
  WriteLn(Box.Gauge.Level);
  Box.Free;
  Box := TJson.Deserialize<TGaugeBox>('{"Gauge":{}}');
  WriteLn(Box.Gauge.Level);
  Box.Free;
end;

begin
  Use;
  WriteLn('live ', TCounter.Live);
end.
