//! Public C ABI. Sessions are owned and called by one host thread.
use crate::{Circuit,Session,RunState};
use std::{ffi::{c_char,CStr,CString},panic::{catch_unwind,AssertUnwindSafe},ptr,slice};

pub struct Handle { session:Session, error:CString }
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
    match catch_unwind(AssertUnwindSafe(||f(h))){
        Ok(Ok(v))=>{h.error=CString::default();v}
        Ok(Err(e))=>{h.error=cstring(&e);-1}
        Err(_)=>{h.error=cstring("simulation panicked; destroy this session");-1}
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
        Ok(Ok(session))=>Box::into_raw(Box::new(Handle{session,error:CString::default()})),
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
        RunState::ResetRequested=>Ok(2),RunState::Stopped(e)=>Err(e),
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
