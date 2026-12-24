impl<'a> PickleParser<'a> {
    fn byte(&mut self) -> Result<u8, String> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| "truncated Ren'Py pickle".to_string())?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err("truncated Ren'Py pickle".into());
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn pop(&mut self) -> Result<RValue, String> {
        match self.stack.pop() {
            Some(StackItem::Val(v)) => Ok(v),
            _ => Err("Ren'Py pickle stack underflow".into()),
        }
    }
    fn pop_mark(&mut self) -> Result<Vec<RValue>, String> {
        let mut vals = Vec::new();
        loop {
            match self.stack.pop() {
                Some(StackItem::Val(v)) => vals.push(v),
                Some(StackItem::Mark) => break,
                None => return Err("Ren'Py pickle missing MARK".into()),
            }
        }
        vals.reverse();
        Ok(vals)
    }
    fn push(&mut self, v: RValue) {
        self.stack.push(StackItem::Val(v));
    }
    fn memo_get(&self, id: usize) -> Result<RValue, String> {
        self.memo
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Ren'Py pickle bad memo id {id}"))
    }
    fn read_unicode(&mut self, n: usize) -> Result<RValue, String> {
        let b = self.take(n)?;
        let s = std::str::from_utf8(b).map_err(|_| "invalid UTF-8 in Ren'Py pickle".to_string())?;
        Ok(RValue::Str(Rc::from(s)))
    }
    fn read_bytes(&mut self, n: usize) -> Result<RValue, String> {
        let b = self.take(n)?.to_vec();
        Ok(RValue::Bytes(Rc::new(b)))
    }
    fn read_long(&mut self, n: usize) -> Result<RValue, String> {
        let b = self.take(n)?;
        let v = if b.is_empty() {
            BigInt::zero()
        } else {
            BigInt::from_signed_bytes_le(b)
        };
        Ok(RValue::Int(v))
    }
    fn seq_args(v: RValue) -> Result<Vec<RValue>, String> {
        match v {
            RValue::Tuple(t) => Ok(t.as_ref().clone()),
            RValue::List(l) => Ok(l.borrow().clone()),
            _ => Err("Ren'Py pickle NEWOBJ/REDUCE args are not a sequence".into()),
        }
    }
    fn append_item(target: RValue, item: RValue) -> Result<RValue, String> {
        match &target {
            RValue::List(l) => {
                l.borrow_mut().push(item);
                Ok(target)
            }
            RValue::Object(o) => {
                o.borrow_mut().list_items.push(item);
                Ok(target)
            }
            _ => Err("Ren'Py pickle APPEND on non-list".into()),
        }
    }
    fn append_items(target: RValue, items: Vec<RValue>) -> Result<RValue, String> {
        match &target {
            RValue::List(l) => {
                l.borrow_mut().extend(items);
                Ok(target)
            }
            RValue::Object(o) => {
                o.borrow_mut().list_items.extend(items);
                Ok(target)
            }
            _ => Err("Ren'Py pickle APPENDS on non-list".into()),
        }
    }
    fn set_item(target: RValue, k: RValue, v: RValue) -> Result<RValue, String> {
        match &target {
            RValue::Dict(d) => {
                dict_set(&mut d.borrow_mut(), k, v);
                Ok(target)
            }
            RValue::Object(o) => {
                dict_set(&mut o.borrow_mut().dict_items, k, v);
                Ok(target)
            }
            _ => Err("Ren'Py pickle SETITEM on non-dict".into()),
        }
    }
    fn add_items(target: RValue, items: Vec<RValue>) -> Result<RValue, String> {
        match &target {
            RValue::Set(s) => {
                s.borrow_mut().extend(items);
                Ok(target)
            }
            RValue::Object(o) => {
                o.borrow_mut().set_items.extend(items);
                Ok(target)
            }
            _ => Err("Ren'Py pickle ADDITEMS on non-set".into()),
        }
    }

}
