program TomlCurrencyRange;

// TToml.Serialize writes a Currency as a float only when reading it back gives the same value;
// past 2^39 a Double may not keep four decimal places, and such values are out-of-range errors.
uses
  System.SysUtils, Puy.Serialization, Puy.Toml;

type
  TPrice = record
    Price: Currency;
  end;

procedure RoundTrip(V: Currency);
begin
  var P := Default(TPrice);
  P.Price := V;
  try
    var Text := TToml.Serialize<TPrice>(P);
    Write(Text);
    var Back := TToml.Deserialize<TPrice>(Text).Price;
    WriteLn(Back, ' ', Back = V);
  except
    on E: ESerializationError do
      for var Error in E.Errors do
        WriteLn(Error.ToString);
  end;
end;

begin
  RoundTrip(549755813887.9999);
  RoundTrip(-549755813887.9999);
  RoundTrip(900000000000000);
  RoundTrip(1.5);
  RoundTrip(2);
  // In range, but the Double comes back as 1000000000000.0002
  RoundTrip(StrToCurr('1000000000000.0003'));
  // High(Currency) and Low(Currency)
  RoundTrip(StrToCurr('922337203685477.5807'));
  RoundTrip(StrToCurr('-922337203685477.5808'));
end.
