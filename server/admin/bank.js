(() => {
  const key = q => q.normalize('NFKC').replace(/[\s？?，,。:：“”"']/gu, '');
  const labels = {pending:'待审核', items:'已发布', history:'变更历史'};
  const actions = {import:'初始版本', approve:'审核发布', edit:'修改答案', delete:'删除', reject:'驳回', restore:'回滚'};
  const errors = {stale:'题库已有变化，请关闭后刷新，再重新核对。',invalid_answer:'请填写有效答案，最多 80 个字符。',
    unchanged:'该答案与现有版本相同。',full:'题库已满，请先整理题目。'};
  window.BankPanel = {
    template:'#bank-template',
    props:['request','time','label'],
    emits:['notify','logout','updated'],
    data:()=>({labels, actions, mode:'pending', query:'', page:1, data:null, busy:false, error:'',
      active:null, draft:'', evidence:[], photo:0, url:'', imageError:'', previewId:0, evidenceError:false}),
    computed:{
      current(){ return new Map((this.data?.items || []).map(r=>[key(r.question),r.answer])); },
      photos(){
        const map = new Map();
        for(const f of this.evidence){
          const q = key(f.question);
          if(!map.has(q)) map.set(q,[]);
          map.get(q).push(f);
        }
        return map;
      },
      rows(){
        const q = this.query.trim().toLowerCase();
        return (this.data?.[this.mode] || []).map((r,index)=>({...r,index,
          current:this.current.get(key(r.question)),shots:this.photos.get(key(r.question)) || []}))
          .filter(r=> !q || [r.question,r.answer,r.before,r.after,r.candidate,r.current].some(v=>v?.toLowerCase().includes(q)))
          .sort((a,b)=>this.mode==='items' ? b.updatedAt-a.updatedAt : b.index-a.index);
      },
      pages(){return Math.max(1,Math.ceil(this.rows.length/20));},
      visible(){return this.rows.slice((this.page-1)*20,this.page*20);},
      shot(){return this.active?.shots[this.photo];}
    },
    watch:{
      mode(){this.page=1;}, query(){this.page=1;},
      pages(n){this.page=Math.min(this.page,n);},
      page(){this.$refs.list.scrollTop=0;}
    },
    mounted(){this.reload();},
    beforeUnmount(){this.controller?.abort();this.clearPhoto();},
    methods:{
      async reload(){
        if(this.busy || this.active) return;
        this.error=''; this.busy=true;
        this.controller?.abort();
        this.controller=new AbortController();
        const signal=this.controller.signal;
        try{
          const d=await this.request('bank',signal);
          if(signal.aborted) return;
          if(!this.data && !d.pending.length) this.mode='items';
          this.data=d;
          this.$emit('updated',d.pending.length);
          this.evidenceError=false;
          this.evidence=(await this.request('bank/reveals',signal)).items;
        }catch(e){
          if(signal.aborted) return;
          if(e.message==='unauthorized') this.$emit('logout');
          else if(this.data) {this.evidenceError=true;this.error='刷新未完成，请重试。';}
          else this.error='题库加载失败，请刷新重试。';
        }finally{this.busy=false;}
      },
      open(row){
        if(this.busy) return;
        this.error=''; this.active=row; this.draft=row.answer || '';
        this.$refs.dialog.showModal();
        this.showPhoto(0);
      },
      clearPhoto(){
        this.previewId++;
        this.imageController?.abort();
        if(this.url) URL.revokeObjectURL(this.url);
        this.url='';this.imageError='';
      },
      close(){
        this.clearPhoto();this.active=null;
        this.$refs.dialog.close();
      },
      async showPhoto(n){
        this.clearPhoto();this.photo=n;
        if(!this.shot) return;
        const id=this.previewId, f=this.shot;
        this.imageController=new AbortController();
        try{
          const blob=await this.request('misses/'+encodeURIComponent(f.deviceId)+'/'+encodeURIComponent(f.name), this.imageController.signal);
          if(id===this.previewId) this.url=URL.createObjectURL(blob.slice(0,blob.size,'image/png'));
        }catch(e){
          if(e.message==='unauthorized') this.$emit('logout');
          else if(id===this.previewId) this.imageError='截图加载失败，点击重试';
        }
      },
      async save(op){
        if(this.busy || !this.active) return;
        const r=this.active;
        const message={delete:'删除后将从共享题库下架，仍可在历史中恢复。',reject:'驳回这条提交？现有答案不会改变。',
          restore:'将这一题的答案恢复为「'+(r.after ?? r.before)+'」？其他题目不会改变。',
          approve:'确认发布答案「'+this.draft.trim()+'」？',edit:'确认将共享答案修改为「'+this.draft.trim()+'」？'};
        if(!confirm(message[op])) return;
        this.busy=true;this.error='';
        try{
          const d=await this.request('bank',this.controller.signal,{op,index:r.index,answer:this.draft.trim(),revision:this.data.revision});
          if(this.controller.signal.aborted) return;
          this.data=d;this.close();
          this.$emit('updated',d.pending.length);
          this.$emit('notify',actions[op]+'成功');
        }catch(e){
          if(e.message==='unauthorized') this.$emit('logout');
          else this.error=errors[e.message] || '保存失败，请刷新后核对。';
        }finally{this.busy=false;}
      }
    }
  };
})();
