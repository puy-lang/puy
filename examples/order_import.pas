program OrderImport;

uses
  Puy.Csv,
  Puy.Json,
  Puy.Serialization,
  System.Generics.Collections,
  System.JSON,
  System.SysUtils;

// Import an order export in CSV, total the orders per product and publish the
// totals as JSON, then read the JSON back to check the grand total.

type
  TOrderLine = record
    [CsvName('order id')]
    OrderId: Integer;
    Customer: string;
    Product: string;
    Quantity: Integer;
    [CsvName('unit price')]
    UnitPrice: Currency;
    // An empty field has no value; a quoted empty field ("") is an empty string.
    Note: Nullable<string>;
  end;

  TProductTotal = record
    Product: string;
    Orders: Integer;
    Quantity: Integer;
    Amount: Currency;
  end;

  TSummary = record
    Source: string;
    Products: TArray<TProductTotal>;
    GrandTotal: Currency;
  end;

const
  Export =
      'order id,customer,product,quantity,unit price,note'#13#10 +
      '1001,"Smith, Anna",Notebook,3,3.20,'#13#10 +
      '1002,Kenji Sato,Pencil set,2,4.75,gift wrap'#13#10 +
      '1003,"Smith, Anna",Pencil set,1,4.75,""'#13#10 +
      '1004,Lee & Co.,Notebook,10,3.00,"bulk price, invoice later"'#13#10 +
      '1005,Marta Ruiz,Desk lamp,1,24.90,'#13#10 +
      '1006,Kenji Sato,Notebook,2,3.20,"says ""rush"""'#13#10 +
      '1007,Lee & Co.,Desk lamp,2,22.50,'#13#10;

function Summarize(const Lines: TArray<TOrderLine>): TSummary;
begin
  Result := Default(TSummary);
  Result.Source := 'orders.csv';
  var Totals := TDictionary<string, TProductTotal>.Create;
  var Order := TList<string>.Create;
  try
    for var Line in Lines do
    begin
      var Total: TProductTotal;
      if not Totals.TryGetValue(Line.Product, Total) then
      begin
        Total := Default(TProductTotal);
        Total.Product := Line.Product;
        Order.Add(Line.Product);
      end;
      Inc(Total.Orders);
      Inc(Total.Quantity, Line.Quantity);
      Total.Amount := Total.Amount + Line.UnitPrice * Line.Quantity;
      Totals.AddOrSetValue(Line.Product, Total);
      Result.GrandTotal := Result.GrandTotal + Line.UnitPrice * Line.Quantity;
    end;
    for var Name in Order do
      Result.Products := Result.Products + [Totals[Name]];
  finally
    Order.Free;
    Totals.Free;
  end;
end;

begin
  // The export uses lower-case headers; two of them are renamed with [CsvName].
  var CsvOptions := TCsvOptions.Default;
  CsvOptions.Serial.Naming := TSerialNaming.snCamelCase;
  var Lines := TCsv.ReadAll<TOrderLine>(Export, CsvOptions);
  WriteLn('Imported ', Length(Lines), ' order lines');
  for var Line in Lines do
  begin
    var Note: string := '-';
    if Line.Note.HasValue then
      Note := '"' + Line.Note.Value + '"';
    WriteLn(
      Format(
        '  #%d %-12s %-10s %2d x %6.2f  note: %s',
        [Line.OrderId, Line.Customer, Line.Product, Line.Quantity, Line.UnitPrice, Note]
      )
    );
  end;

  var Summary := Summarize(Lines);
  var Options := TSerialOptions.Default;
  Options.Naming := TSerialNaming.snCamelCase;
  Options.Indent := 2;
  var Json := TJson.Serialize<TSummary>(Summary, Options);
  WriteLn('Summary JSON:');
  WriteLn(Json);

  // A consumer that only knows the JSON reads it back with the DOM.
  var Doc := TJSONValue.Parse(Json);
  var Published := Doc.GetValue<Currency>('grandTotal');
  // Products keep the order of their first appearance, so index 2 is the desk lamp.
  WriteLn('Lamp revenue: ', Doc.GetValue<string>('products[2].amount'));
  WriteLn('Grand total from JSON: ', Published:0:2);
  WriteLn('Matches the import: ', Published = Summary.GrandTotal);
end.
