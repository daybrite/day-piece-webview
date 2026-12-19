// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Page end of the channel. Executed in the main document after its load completes.
pub(super) const INSTALL: &str = r"((generation, menu, name) => {
    const wake = typeof window.__dayChannelWake === 'function' ? window.__dayChannelWake :
        typeof window.dayMessage === 'function' ? () => window.dayMessage(name, '') : null;
    if (!wake || typeof AbortController !== 'function' || typeof atob !== 'function' || typeof btoa !== 'function') return false;
    if (window.dayChannel && window.dayChannel.close) window.dayChannel.close();
    const limit = 65536, capacity = 16;
    const out = [], pending = new Map(), running = new Map();
    let serial = 0, closed = false, signalled = false;
    const utf8 = new TextEncoder();
    function signal() {
        if (signalled || closed) return;
        signalled = true;
        Promise.resolve().then(() => { if (signalled && !closed) return wake(); }).catch(close);
    }
    function encode(packet) {
        const text = JSON.stringify(packet);
        if (utf8.encode(text).length > limit) throw Error('TooLarge');
        return text;
    }
    function enqueue(text) {
        if (closed) throw Error('Disconnected');
        if (out.length >= capacity * 3) throw Error('Busy');
        out.push(text);
        signal();
    }
    function cancel(id, reason) {
        const p = pending.get(id);
        if (!p) return;
        p.finish(false, reason);
        const index = out.indexOf(p.text);
        if (index >= 0) out.splice(index, 1);
        else if (!closed) {
            try { enqueue(encode({kind:'cancel',id})); } catch (e) { close(); }
        }
    }
    function request(method, value, options = {}) {
        return new Promise((resolve, reject) => {
            if (pending.size >= capacity) throw Error('Busy');
            if (options.signal && options.signal.aborted) throw Error('Cancelled');
            const id = ++serial;
            const text = encode({kind:'call', id, method, value});
            enqueue(text);
            const timer = setTimeout(() => cancel(id, 'Timeout'), options.timeout == null ? 15000 : options.timeout);
            const abort = () => cancel(id, 'Cancelled');
            pending.set(id, {text,finish(ok, result) {
                clearTimeout(timer);
                if (options.signal) options.signal.removeEventListener('abort',abort);
                pending.delete(id);
                if (ok) resolve(result); else reject(Error(result));
            }});
            if (options.signal) options.signal.addEventListener('abort',abort,{once:true});
        });
    }
    // One acknowledged chunk in flight per stream. No concatenation of the full body.
    async function sendBytes(method, bytes, options) {
        return sendStream(method, [bytes], options);
    }
    async function sendStream(method, source, options) {
        const stream = ++serial;
        let offset = 0;
        for await (const bytes of source) {
            if (!(bytes instanceof Uint8Array)) throw TypeError('Uint8Array');
            for (let i=0; i<bytes.length; i+=24576) {
                const slice = bytes.subarray(i, i+24576);
                let text = '';
                for (const b of slice) text += String.fromCharCode(b);
                await request('$bytes', {method,stream,offset,end:false,data:btoa(text)}, options);
                offset += slice.length;
            }
        }
        await request('$bytes', {method,stream,offset,end:true,data:''}, options);
    }
    function receive(packet) {
        const {kind,id,method,value,error} = packet;
        if (kind === 'reply') {
            if (pending.has(id)) pending.get(id).finish(error == null, error == null ? value : error);
        } else if (kind === 'cancel') {
            if (running.has(id)) running.get(id).abort();
            running.delete(id);
        } else if (kind === 'call') {
            const controller = new AbortController();
            const reply = (result, failure) => {
                if (!running.delete(id) || closed) return;
                try { enqueue(encode({kind:'reply',id,value:result,error:failure})); }
                catch (e) { try { enqueue(encode({kind:'reply',id,error:'TooLarge'})); } catch (e) { close(); } }
            };
            if (running.size >= capacity) {
                enqueue(encode({kind:'reply',id,error:'Busy'}));
                return;
            }
            running.set(id, controller);
            Promise.resolve().then(() => {
                if (controller.signal.aborted) return;
                if (method === '$bytes') {
                    if (!api.onbytes) throw Error('Unhandled');
                    const bytes = Uint8Array.from(atob(value.data), c => c.charCodeAt(0));
                    return api.onbytes(value.method, bytes, {stream:value.stream,offset:value.offset,end:value.end}, controller.signal);
                }
                if (!api.onrequest) throw Error('Unhandled');
                return api.onrequest(method,value,controller.signal);
            }).then(result => reply(result), e => reply(null,String(e && e.message != null ? e.message : e)));
        }
    }
    let popup, previous;
    function dismiss(restore = true) {
        if (!popup) return;
        popup.remove(); popup = null;
        if (restore && previous && previous.isConnected) previous.focus({preventScroll:true});
    }
    function outside(e) { if (popup && !popup.contains(e.target)) dismiss(false); }
    function open(target,x,y) {
        dismiss();
        if (!target || typeof target.closest !== 'function') return false;
        const element = target.closest('[data-day-menu]') || target;
        const key = element.getAttribute('data-day-menu') || '';
        const commands = menu.filter(c => c.target == null || c.target === key);
        if (!commands.length) return false;
        previous = document.activeElement;
        const selection = typeof target.selectionStart === 'number' ?
            target.value.slice(target.selectionStart,target.selectionEnd) : String(window.getSelection() || '');
        const limit = /[\uD800-\uDBFF]/.test(selection.charAt(4095)) ? 4095 : 4096;
        const context = {target:key,x,y,selection:selection.slice(0,limit),truncated:selection.length>limit};
        popup = document.createElement('div');
        popup.setAttribute('role','menu');
        popup.style.cssText='position:fixed;z-index:2147483647;background:Canvas;color:CanvasText;border:1px solid;padding:4px;max-height:95vh;max-width:95vw;overflow:auto';
        const buttons = commands.map(command => {
            const b = document.createElement('button');
            b.type='button'; b.setAttribute('role','menuitem'); b.tabIndex=-1;
            b.textContent=command.label;
            b.style.cssText='display:block;width:100%;text-align:start;padding:.4em .8em;font:inherit';
            b.onclick = () => {
                dismiss();
                request('$menu',{...context,id:command.id}).catch(() => {});
            };
            popup.appendChild(b);
            return b;
        });
        let index = 0;
        popup.onkeydown = event => {
            switch (event.key) {
                case 'Tab': dismiss(); return;
                case 'Escape': dismiss(); break;
                case 'ArrowUp': index=(index+buttons.length-1)%buttons.length; break;
                case 'ArrowDown': index=(index+1)%buttons.length; break;
                case 'Home': index=0; break;
                case 'End': index=buttons.length-1; break;
                default: return;
            }
            event.preventDefault(); event.stopPropagation();
            if (popup) buttons[index].focus();
        };
        document.body.appendChild(popup);
        popup.style.left = Math.max(0,Math.min(x,innerWidth-popup.offsetWidth))+'px';
        popup.style.top = Math.max(0,Math.min(y,innerHeight-popup.offsetHeight))+'px';
        buttons[0].focus({preventScroll:true});
        return true;
    }
    function context(e) {
        if (e.defaultPrevented || (popup && popup.contains(e.target))) return;
        if (open(e.target,e.clientX,e.clientY)) e.preventDefault();
    }
    function keyboard(e) {
        if (e.defaultPrevented || !(e.key==='ContextMenu' || (e.shiftKey && e.key==='F10'))) return;
        const rect = e.target.getBoundingClientRect();
        if (open(e.target,rect.left,rect.bottom)) e.preventDefault();
    }
    function close() {
        if (closed) return;
        closed=true; dismiss(false);
        Promise.resolve().then(wake).catch(()=>{});
        for (const p of pending.values()) p.finish(false,'Disconnected');
        for (const c of running.values()) c.abort();
        running.clear(); out.length=0;
        document.removeEventListener('contextmenu',context);
        document.removeEventListener('keydown',keyboard);
        document.removeEventListener('pointerdown',outside,true);
        window.removeEventListener('pagehide',close);
    }
    const api = {generation,request,sendBytes,sendStream,onrequest:null,onbytes:null,close,
        get closed() { return closed; },
        exchange(epoch,text) {
            if (closed || epoch!==generation) return null;
            signalled=false;
            if (text) receive(JSON.parse(text));
            const next=out.shift();
            if (out.length) signal();
            return next ? JSON.parse(next) : {};
        }
    };
    window.dayChannel=api;
    if (menu.length) {
        document.addEventListener('contextmenu',context);
        document.addEventListener('keydown',keyboard);
        document.addEventListener('pointerdown',outside,true);
    }
    window.addEventListener('pagehide',close);
    window.dispatchEvent(new CustomEvent('daychannelready',{detail:api}));
    return true;
})";
