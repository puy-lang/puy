program Pipeline;

// Lightweight tasks within one isolate: futures, channels that connect the stages of a
// pipeline, a pool of workers reading from one channel, a task group that waits for its
// children and cancels them on failure, TTask.Select over several channels and a timer, and
// deadlines with TTask.WithTimeout.

uses
  Puy.Isolates,
  Puy.Tasks,
  System.SysUtils;

type
  TOrder = record
    Id: Integer;
    Item: string;
    Quantity: Integer;
  end;

  TPriced = record
    Order: TOrder;
    Total: Currency;
  end;

function PriceOf(const Item: string): Currency;
begin
  if Item = 'apple' then
    Result := 1.20
  else if Item = 'bread' then
    Result := 2.50
  else if Item = 'cheese' then
    Result := 4.75
  else
    raise EArgumentException.CreateFmt('unknown item ''%s''', [Item]);
end;

procedure RunPipeline;
const
  Items: array[0..3] of string = ('apple', 'bread', 'cheese', 'apple');
begin
  // Stage 1 produces orders, stage 2 (three workers) prices them, the main task sums up.
  var Orders := TChannel<TOrder>.Create(4);
  var Priced := TChannel<TPriced>.Create(4);
  var Producer := TTask.Future(
    procedure
    begin
      for var I := 1 to 8 do
      begin
        var Order := Default(TOrder);
        Order.Id := I;
        Order.Item := Items[I mod Length(Items)];
        Order.Quantity := I;
        Orders.Send(Order);
      end;
      // Closing ends the workers' for..in once the buffered orders are taken.
      Orders.Close;
    end
  );

  // The workers run in a group; once all of them are done, the results channel is closed.
  var Pricing := TTask.Future(
    procedure
    begin
      TTask.Group(
        procedure(G: TTaskGroup)
        begin
          for var W := 1 to 3 do
            G.Future(
              procedure
              begin
                for var Order in Orders do
                begin
                  var P := Default(TPriced);
                  P.Order := Order;
                  P.Total := PriceOf(Order.Item) * Order.Quantity;
                  Priced.Send(P);
                end;
              end
            );
        end
      );
      Priced.Close;
    end
  );

  // Meanwhile the main task sums up the results as they come.
  var Sum: Currency := 0;
  var Count := 0;
  for var P in Priced do
  begin
    Sum := Sum + P.Total;
    Inc(Count);
  end;
  Producer.Wait;
  Pricing.Wait;
  WriteLn(Format('priced %d orders, total %.2f', [Count, Sum]));
end;

procedure GroupFailure;
begin
  // A child that fails cancels its siblings, and the group raises the first failure.
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        G.Future(
          procedure
          begin
            try
              Sleep(1000);
              WriteLn('never printed');
            except
              on E: ECanceledError do
                WriteLn('slow child was canceled');
            end;
          end
        );
        G.Future(
          procedure
          begin
            WriteLn('price of fish: ', PriceOf('fish'));
          end
        );
      end
    );
  except
    on E: EArgumentException do
      WriteLn('group failed: ', E.Message);
  end;
end;

procedure SelectAndTimeouts;
begin
  // Futures carry a value back; Value waits for it.
  var Square := TTask.Future<Integer>(
    function: Integer
    begin
      Sleep(5);
      Result := 12 * 12;
    end
  );
  WriteLn('12 squared is ', Square.Value);

  // Select waits for whichever case is ready first: a value on either channel, or the timer.
  var Fast := TChannel<string>.Create;
  var Slow := TChannel<string>.Create;
  TTask.Future(
    procedure
    begin
      Sleep(10);
      Fast.Send('fast reply')
    end
  );
  TTask.Future(
    procedure
    begin
      Sleep(500);
      Slow.Send('slow reply')
    end
  );
  var RFast := Fast.Receiving;
  var RSlow := Slow.Receiving;
  for var Round := 1 to 2 do
    case TTask.Select([RFast, RSlow, TTask.After(50)]) of
      0: WriteLn('select: ', RFast.Value);
      1: WriteLn('select: ', RSlow.Value);
      2: WriteLn('select: nothing within 50 ms');
    end;

  // WithTimeout cancels the work when the deadline passes.
  try
    TTask.WithTimeout(
      20,
      procedure
      begin
        Slow.Receive;
      end
    );
  except
    on E: ETimeoutError do
      WriteLn('timed out: ', E.ClassName);
  end;
end;

begin
  RunPipeline;
  GroupFailure;
  SelectAndTimeouts;
end.
