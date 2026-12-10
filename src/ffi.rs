//! Public C ABI. Sessions are owned and called by one host thread.
use crate::{Circuit,Session,RunState};
use std::{ffi::{c_char,CStr,CString},panic::{catch_unwind,AssertUnwindSafe},ptr,slice};

pub struct Handle { session:Session, error:CString, faulted:bool }
thread_local! { static CREATE_ERROR: std::cell::RefCell<CString> = std::cell::RefCell::new(CString::default()); }
fn cstring(s:&str)->CString{CString::new(s.replace('\0'," ")).unwrap_or_default()}
unsafe fn string<'a>(p:*const c_char)->Result<&'a str,String>{
    if p.is_null(){return Err("null string".into());}
    CStr::from_ptr(p).to_str().map_err(|e|e.to_string())
}
unsafe fn bytes<'a>(p:*const u8,n:usize)->Result<&'a [u8],String>{
    if n==0{return Ok(&[]);}
    if p.is_null() || n>isize::MAX as usize{return Err("invalid buffer".into());}
    Ok(slice::from_raw_parts(p,n))
}
fn guarded(h:*mut Handle, f:impl FnOnce(&mut Handle)->Result<i32,String>)->i32{
    if h.is_null(){return -1;}
    let h=unsafe{&mut *h};
    if h.faulted {return -1;}
    match catch_unwind(AssertUnwindSafe(||f(h))){
        Ok(Ok(v))=>{h.error=CString::default();v}
        Ok(Err(e))=>{h.error=cstring(&e);-1}
        Err(_)=>{h.faulted=true;h.error=cstring("simulation panicked; destroy this session");-1}
    }
}
#[no_mangle]
pub extern "C" fn pn_abi_version()->u32{1}
#[no_mangle]
pub unsafe extern "C" fn pn_create(config:*const c_char)->*mut Handle{
    let result=catch_unwind(AssertUnwindSafe(||{
        let circuit=Circuit::from_json(string(config)?)?;
        Session::new(circuit)
    }));
    match result {
        Ok(Ok(session))=>Box::into_raw(Box::new(Handle{session,error:CString::default(),faulted:false})),
        other=>{
            let error=match other{Ok(Err(e))=>e,_=>"session initialization panicked".into()};
            CREATE_ERROR.with(|v|*v.borrow_mut()=cstring(&error));ptr::null_mut()
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn pn_destroy(h:*mut Handle){if !h.is_null(){drop(Box::from_raw(h));}}
#[no_mangle]
pub unsafe extern "C" fn pn_last_error(h:*const Handle)->*const c_char{
    if h.is_null(){CREATE_ERROR.with(|v|v.borrow().as_ptr())}else{(*h).error.as_ptr()}
}
#[no_mangle]
pub unsafe extern "C" fn pn_load_rom(h:*mut Handle,data:*const u8,n:usize)->i32{
    guarded(h,|h|{h.session.load_rom(bytes(data,n)?)?;Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_write_flash(h:*mut Handle,offset:usize,data:*const u8,n:usize)->i32{
    guarded(h,|h|{h.session.write_flash(offset,bytes(data,n)?)?;Ok(0)})
}
#[no_mangle]
pub extern "C" fn pn_boot(h:*mut Handle)->i32{guarded(h,|h|{h.session.boot()?;Ok(0)})}
#[no_mangle]
pub extern "C" fn pn_run(h:*mut Handle,budget:u64)->i32{
    guarded(h,|h|match h.session.run(budget)?{
        RunState::BudgetReached=>Ok(0),RunState::Halted=>Ok(1),
        RunState::ResetRequested=>Ok(2),RunState::DebugPaused=>Ok(3),RunState::Stopped(e)=>Err(e),
    })
}
#[no_mangle]
pub unsafe extern "C" fn pn_set_parameter(h:*mut Handle,id:*const c_char,key:*const c_char,value:*const c_char)->i32{
    guarded(h,|h|{h.session.configure(string(id)?,string(key)?,serde_json::from_str(string(value)?).map_err(|e|e.to_string())?)?;Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_snapshot(h:*mut Handle,out:*mut *mut c_char)->i32{
    guarded(h,|h|{
        if out.is_null(){return Err("null output pointer".into());}
        *out=cstring(&h.session.snapshot().to_string()).into_raw();Ok(0)
    })
}
#[no_mangle]
pub unsafe extern "C" fn pn_take_uart(h:*mut Handle,out:*mut *mut u8,len:*mut usize)->i32{
    guarded(h,|h|{
        if out.is_null() || len.is_null(){return Err("null output pointer".into());}
        let data=h.session.take_uart().into_boxed_slice();*len=data.len();
        *out=if data.is_empty(){ptr::null_mut()}else{Box::into_raw(data) as *mut u8};Ok(0)
    })
}
#[no_mangle]
pub unsafe extern "C" fn pn_free_bytes(p:*mut u8,n:usize){if !p.is_null(){drop(Box::from_raw(ptr::slice_from_raw_parts_mut(p,n)));}}
#[no_mangle]
pub unsafe extern "C" fn pn_free_string(p:*mut c_char){if !p.is_null(){drop(CString::from_raw(p));}}

#[no_mangle]
pub extern "C" fn pn_pause(h:*mut Handle)->i32{guarded(h,|h|{h.session.pause()?;Ok(0)})}
#[no_mangle]
pub extern "C" fn pn_resume(h:*mut Handle)->i32{guarded(h,|h|{h.session.resume()?;Ok(0)})}
#[no_mangle]
pub extern "C" fn pn_stop(h:*mut Handle)->i32{guarded(h,|h|{h.session.stop()?;Ok(0)})}
#[no_mangle]
pub unsafe extern "C" fn pn_reset(h:*mut Handle,cause:*mut u32)->i32{
    guarded(h,|h|{if cause.is_null(){return Err("null cause pointer".into());} *cause=h.session.reset()?;Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_clock(h:*mut Handle,cycle:*mut u64,hz:*mut u64)->i32{
    guarded(h,|h|{if cycle.is_null()||hz.is_null(){return Err("null clock pointer".into());} *cycle=h.session.cycle();*hz=h.session.clock_hz();Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_capabilities(h:*mut Handle,out:*mut *mut c_char)->i32{
    guarded(h,|h|{if out.is_null(){return Err("null output pointer".into());} *out=cstring(&h.session.capabilities().to_string()).into_raw();Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_take_events(h:*mut Handle,out:*mut *mut c_char)->i32{
    guarded(h,|h|{if out.is_null(){return Err("null output pointer".into());}
        *out=cstring(&serde_json::to_string(&h.session.take_events()).map_err(|e|e.to_string())?).into_raw();Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_send_uart(h:*mut Handle,port:u32,data:*const u8,n:usize,accepted:*mut usize)->i32{
    guarded(h,|h|{if accepted.is_null(){return Err("null count pointer".into());}
        *accepted=h.session.send_uart(port as usize,bytes(data,n)?)?;Ok(0)})
}
#[no_mangle]
pub unsafe extern "C" fn pn_push_pcm(h:*mut Handle,port:u32,data:*const i16,frames:usize,accepted:*mut usize)->i32{
    guarded(h,|h|{
        if accepted.is_null() || frames>isize::MAX as usize/4 || (frames!=0 && (data.is_null() || !data.is_aligned())) {return Err("invalid PCM buffer".into());}
        let samples:&[[i16;2]]=if frames==0{&[]}else{slice::from_raw_parts(data.cast::<[i16;2]>(),frames)};
        *accepted=h.session.push_pcm(port as usize,samples)?;Ok(0)
    })
}
#[no_mangle]
pub unsafe extern "C" fn pn_audio_snapshot(h:*mut Handle,out:*mut *mut u8,len:*mut usize,rate:*mut u32,frames:*mut u64)->i32{
    guarded(h,|h|{
        if out.is_null()||len.is_null()||rate.is_null()||frames.is_null(){return Err("null output pointer".into());}
        let (samples,hz,total)=h.session.audio();
        let data:Box<[u8]>=samples.iter().flat_map(|sample|sample.to_le_bytes()).collect::<Vec<_>>().into_boxed_slice();
        *rate=hz;*frames=total;*len=data.len();*out=if data.is_empty(){ptr::null_mut()}else{Box::into_raw(data) as *mut u8};Ok(0)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pn_debug(h:*mut Handle,request:*const c_char,out:*mut *mut c_char)->i32{
    guarded(h,|h|{if out.is_null(){return Err("null output pointer".into())}
        let request=serde_json::from_str(string(request)?).map_err(|e|e.to_string())?;
        *out=cstring(&h.session.debug(request)?.to_string()).into_raw();Ok(0)})
}

#[no_mangle]
pub unsafe extern "C" fn pn_network(h:*mut Handle,request:*const c_char,data:*const u8,size:usize,out:*mut *mut c_char)->i32{
    guarded(h,|h|{if out.is_null(){return Err("null output pointer".into())}
        let request=serde_json::from_str(string(request)?).map_err(|e|e.to_string())?;
        *out=cstring(&h.session.network(request,bytes(data,size)?)?.to_string()).into_raw();Ok(0)})
}

/// Ownership of context is transferred on entry; release is called once.
type ModelCallback=unsafe extern "C" fn(*mut std::ffi::c_void,*const c_char,*mut c_char,usize)->i32;
type ModelRelease=unsafe extern "C" fn(*mut std::ffi::c_void);
struct CallbackOwner{context:*mut std::ffi::c_void,callback:Option<ModelCallback>,release:Option<ModelRelease>}
impl Drop for CallbackOwner{fn drop(&mut self){if let Some(release)=self.release{unsafe{release(self.context)}}}}
impl CallbackOwner{
    fn invoke(&self,request:&serde_json::Value)->Result<serde_json::Value,String>{
        let callback=self.callback.ok_or("missing host model callback")?;
        let request=cstring(&request.to_string());let mut output=vec![0u8;65536];
        let status=unsafe{callback(self.context,request.as_ptr(),output.as_mut_ptr().cast(),output.len())};
        if status!=0{return Err(format!("host callback returned {status}"))}
        let response=CStr::from_bytes_until_nul(&output).map_err(|_|"host response is not NUL terminated")?.to_str().map_err(|e|e.to_string())?;
        serde_json::from_str(response).map_err(|e|e.to_string())
    }
}
#[no_mangle]
pub unsafe extern "C" fn pn_create_host(config:*const c_char,definitions:*const c_char,callback:Option<ModelCallback>,context:*mut std::ffi::c_void,release:Option<ModelRelease>)->*mut Handle{
    let owner=CallbackOwner{context,callback,release};
    let result=catch_unwind(AssertUnwindSafe(move||{
        if owner.callback.is_none(){return Err("missing host callback".into())}
        let circuit=Circuit::from_json(string(config)?)?;
        let defs:Vec<crate::host::Definition>=serde_json::from_str(string(definitions)?).map_err(|e|e.to_string())?;
        let dispatcher=crate::host::Dispatcher::new(move|request|owner.invoke(request));
        Session::new_with_host(circuit,&defs,dispatcher)
    }));
    match result{
        Ok(Ok(session))=>Box::into_raw(Box::new(Handle{session,error:CString::default(),faulted:false})),
        other=>{let error=match other{Ok(Err(e))=>e,_=>"host session initialization panicked".into()};CREATE_ERROR.with(|v|*v.borrow_mut()=cstring(&error));ptr::null_mut()}
    }
}
