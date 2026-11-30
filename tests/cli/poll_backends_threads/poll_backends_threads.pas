program PollBackendsThreads;

// With one thread for the file operations, a TPoll with another backend than the runtime's
// waits without taking it: another task still writes and reads a file, then sends what it
// read to the socket the Wait is for.
uses
  System.SysUtils, System.IOUtils, Puy.IO, Puy.IO.Poll, Puy.Net.Sockets, Puy.Platform,
  Puy.Tasks;

begin
  var Poll := TPoll.Create(TIOBackend.Select);
  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Udp, [TPollEvent.Read], 1);
  var Sender := TTask.Future(
    procedure
    begin
      Sleep(50);
      TFile.WriteAllText('note.txt', 'x');
      var Text := TFile.ReadAllText('note.txt');
      Udp.SendTo(TEncoding.UTF8.GetBytes(Text), Udp.LocalEndPoint);
    end);
  var Ready := Poll.Wait(20000);
  WriteLn('ready: ', Length(Ready));
  Sender.Wait;
end.
