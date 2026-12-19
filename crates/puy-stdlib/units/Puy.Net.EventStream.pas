unit Puy.Net.EventStream;

// Server-sent events: the event stream format of the WHATWG HTML standard (text/event-stream).
// TEventStreamWriter writes events to a stream (THttpServerResponse.EventStream hands one to its
// procedure); TEventStreamReader reads them back one at a time. There is no reconnection.
// See docs/spec/stdlib/Puy.Net.EventStream/README.md.

interface

uses
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.EventStream/TEventStreamWriter.Interface.inc}
{$I Puy.Net.EventStream/TEventStreamReader.Interface.inc}

implementation

uses
  System.Math;

{$I Puy.Net.EventStream/TEventStreamWriter.Implementation.inc}
{$I Puy.Net.EventStream/TEventStreamReader.Implementation.inc}

end.
