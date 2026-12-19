// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
// Synthetic documents exercising the exact shipped page runtime.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const source = readFileSync(new URL('../src/channel_script.rs',import.meta.url),'utf8');
const install = source.match(/INSTALL: &str = r"([\s\S]+)";/)[1];
function fixture(wired = true) {
    const window = new EventTarget(), document = new EventTarget(), signals = [];
    if (wired) window.dayMessage = (...args) => {signals.push(args);};
    const setup = vm.runInNewContext(install, {window, document, CustomEvent, TextEncoder,
        AbortController, atob, btoa, Uint8Array, setTimeout, clearTimeout});
    const start = (n=1) => setup(n, [], '__dayChannelSignal');
    const exchange = (packet, generation=1) =>
        window.dayChannel.exchange(generation, packet && JSON.stringify(packet));
    return {start, window, exchange, signals};
}
const tick = () => new Promise(resolve=>setImmediate(resolve));

test('no host and no protocol, then generation rotation detaches stale endpoints',async()=>{
    assert.equal(fixture(false).start(),false);
    const {start,window,exchange} = fixture();
    assert.equal(start(),true);
    const old = window.dayChannel;
    const pending=old.request('fixture',0);
    start(2);
    await assert.rejects(pending,/Disconnected/);
    assert.equal(old.exchange(1,null),null);
    assert.equal(exchange(null,1),null);
    const live=window.dayChannel.request('fixture',0);
    window.dispatchEvent(new Event('pagehide'));
    await assert.rejects(live,/Disconnected/);
});

test('bounded FIFO, coalesced empty wakeups, independent out-of-order replies',async()=>{
    const {start,window,exchange,signals}=fixture();
    start();
    const requests=Array.from({length:16},(_,i)=>window.dayChannel.request('fixture',i));
    await assert.rejects(window.dayChannel.request('overflow'),/Busy/);
    assert.deepEqual(signals,[['__dayChannelSignal','']]);
    const packets=requests.map(()=>exchange());
    assert.deepEqual(packets.map(p=>p.value),Array.from({length:16},(_,i)=>i));
    for(const {id,value} of packets.reverse()) exchange({id,kind:'reply',value});
    assert.deepEqual(await Promise.all(requests),Array.from({length:16},(_,i)=>i));
});

test('UTF-8 limit, cyclic input, cancellation before and after send, timeouts and late replies',async()=>{
    const {start,window,exchange}=fixture(); start();
    const {request}=window.dayChannel;
    await assert.rejects(request('fixture','🌅'.repeat(17000)),/TooLarge/);
    const cycle={}; cycle.loop=cycle;
    await assert.rejects(request('fixture',cycle),/circular/i);
    const controller=new AbortController();
    const p=request('fixture',null,{signal:controller.signal});
    controller.abort();
    await assert.rejects(p,/Cancelled/);
    assert.equal(exchange().kind,undefined);
    const slow=request('fixture',1,{timeout:5});
    const {id}=exchange();
    await assert.rejects(slow,/Timeout/);
    assert.equal(exchange().kind,'cancel');
    exchange({kind:'reply',id,value:'late'});
    const fresh=request('fixture',1);
    exchange({kind:'reply',id:exchange().id,error:'failure'});
    await assert.rejects(fresh,/failure/);
});

test('abort sent to async handler, no late response after abort',async()=>{
    const {start,window,exchange}=fixture(); start();
    let signal,complete;
    window.dayChannel.onrequest=(_method,_value,s)=>{signal=s;return new Promise(r=>{complete=r;});};
    exchange({kind:'call',id:11,method:'fixture'});
    await tick();
    exchange({kind:'cancel',id:11});
    assert.equal(signal.aborted,true);
    complete('discard');
    await tick();
    assert.equal(exchange().kind,undefined);
});

test('stream pulls only after acknowledgements and preserves arbitrary bytes and offsets',async()=>{
    const {start,window,exchange}=fixture(); start();
    const bytes=Uint8Array.from({length:50001},(_,i)=>i%256);
    let pulled=0;
    async function* blocks(){pulled++;yield bytes;pulled++;yield Uint8Array.of(255);}
    const complete=window.dayChannel.sendStream('fixture',blocks());
    let received=[];
    for(let i=0;i<5;i++){
        await tick();
        const {id,value,method}=exchange();
        assert.equal(method,'$bytes');
        assert.equal(value.end,i===4);
        assert.equal(value.offset,received.length);
        assert.equal(pulled,i<3?1:2);
        const block=Buffer.from(value.data,'base64');
        assert.ok(block.length<=24576);
        received.push(...block);
        assert.equal(exchange().kind,undefined);
        exchange({kind:'reply',id});
    }
    await complete;
    assert.deepEqual(received,[...bytes,255]);
});

test('rejected stream stops the producer and never sends a terminal success',async()=>{
    const {start,window,exchange}=fixture(); start();
    const pending=window.dayChannel.sendBytes('fixture',new Uint8Array(50000));
    await tick();
    exchange({kind:'reply',id:exchange().id,error:'NoSpace'});
    await assert.rejects(pending,/NoSpace/);
    assert.equal(exchange().kind,undefined);
});
